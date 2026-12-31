// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

  function guardLabel(guard) {
    const value = publicText(guard);
    if (!value) return tx("flowExecUnknown");
    if (value === "read_only_mutation_blocked") return tx("flowBlocked");
    if (value.startsWith("read_only")) return tx("flowNoExec");
    return value;
  }

  /* One-shot emphasis that ties a selected control to the region it reveals. */
  function flashContext(node) {
    if (!node || preferReducedMotion() || document.hidden) return;
    node.classList.remove("ed-flash");
    void node.offsetWidth;
    node.classList.add("ed-flash");
    const clear = (ev) => {
      if (ev.target !== node) return;
      node.classList.remove("ed-flash");
      node.removeEventListener("animationend", clear);
    };
    node.addEventListener("animationend", clear);
  }

  function revealNode(node) {
    if (!node || typeof node.scrollIntoView !== "function") return;
    node.scrollIntoView({ block: "nearest", behavior: preferReducedMotion() ? "auto" : "smooth" });
  }

  function carryOpenState(fromNode, toNode) {
    const before = fromNode.querySelectorAll("details");
    const after = toNode.querySelectorAll("details");
    if (before.length !== after.length) return;
    before.forEach((d, idx) => {
      if (d.open) after[idx].open = true;
    });
  }

  /* Extract normalized actual LLM token usage from a recorded trajectory step or usage object. */
  function extractStepUsage(src) {
    if (!src || typeof src !== "object") return null;
    const u = src.usage && typeof src.usage === "object" ? src.usage : src;
    const tin = finiteOrNull(
      u.input_tokens != null ? u.input_tokens : (u.prompt_tokens != null ? u.prompt_tokens : src.input_tokens)
    );
    const tout = finiteOrNull(
      u.output_tokens != null ? u.output_tokens : (u.completion_tokens != null ? u.completion_tokens : src.output_tokens)
    );
    const cached = finiteOrNull(u.cached_tokens);
    const reasoning = finiteOrNull(u.reasoning_tokens);
    const rawTotal = finiteOrNull(u.total_tokens != null ? u.total_tokens : src.tokens);
    const total = rawTotal !== null ? rawTotal : (tin !== null && tout !== null ? tin + tout : null);
    if (tin === null && tout === null && total === null) return null;
    return {
      input: tin,
      output: tout,
      cached,
      reasoning,
      total,
      tier: publicText(u.tier),
    };
  }

  function formatUsageLine(u) {
    if (!u) return "";
    const nm = tx("notMeasured");
    const isEn = uiLocale() === "en";
    const fmt = (n) => (n === null ? nm : Math.round(n).toLocaleString(isEn ? "en-US" : "ko-KR"));
    if (u.tier === "t0" && u.total === 0) {
      return isEn ? "0 (No LLM call)" : "0 (LLM 미호출)";
    }
    const parts = [];
    if (u.input !== null || u.output !== null) {
      parts.push(tx("ioTokensInOut", { i: fmt(u.input), o: fmt(u.output) }));
    } else if (u.total !== null) {
      parts.push(fmt(u.total));
    }
    if (u.cached !== null && u.cached > 0) {
      parts.push(isEn ? `cached ${fmt(u.cached)}` : `캐시 ${fmt(u.cached)}`);
    }
    if (u.reasoning !== null && u.reasoning > 0) {
      parts.push(isEn ? `reasoning ${fmt(u.reasoning)}` : `추론 ${fmt(u.reasoning)}`);
    }
    if (u.total !== null && (u.input !== null || u.output !== null)) {
      parts.push(isEn ? `total ${fmt(u.total)}` : `합계 ${fmt(u.total)}`);
    }
    return parts.join(" · ");
  }

  function formatLiveDurationMs(ms) {
    const n = finiteOrNull(ms);
    if (n === null || n < 0) return tx("unknown");
    if (n < 1000) return `${Math.round(n)}ms`;
    return `${(n / 1000).toFixed(1)}s`;
  }

  function isRealModelId(raw) {
    const s = publicText(raw);
    if (!s) return false;
    return !/^(운영 AI 서비스|결정적 데이터 분석|안전 정책 가드|조회 전용 안전 안내|Bragi 로컬)/.test(s);
  }

  /* Run-record step fields. Every row is a recorded public value or an explicit not-measured label
     for fields that actually apply to that phase (avoid flooding non-LLM/non-query steps with N/A). */
  function buildStepIoNode(step, state) {
    const nm = tx("notMeasured");
    const pr = step.prompt && typeof step.prompt === "object" ? step.prompt : null;
    const d = step.details && typeof step.details === "object" ? step.details : null;
    const phase = String(step.phase || "").toLowerCase();
    const isQueryPhase = phase === "ontology_query" || phase === "policy_audit" || phase === "retrieval" || phase === "query";
    const isModelPhase = phase === "generation" || phase === "prompt_assembly" || phase === "llm" || phase === "reasoning";
    const stepUsage = extractStepUsage(step);
    const rows = [];
    const add = (id, label, value, required) => {
      if (!value && !required) return;
      rows.push(
        el("div", { className: "ed-kv-row", "data-io": id, "data-measured": value ? "true" : "false" }, [
          el("dt", null, label),
          el("dd", null, value || nm),
        ])
      );
    };
    const inputVal =
      publicText(step.input) ||
      (d && publicText(d.intent) ? tx("ioIntent", { v: publicText(d.intent) }) : "") ||
      (d && publicText(d.context) ? publicText(d.context) : "") ||
      (pr && publicText(pr.user_prompt) ? tx("ioPromptBelow") : "");
    add("input", tx("ioInput"), inputVal, true);

    const refsVal = Array.isArray(step.queries) && step.queries.length > 0
      ? tx("flowLookups", { n: step.queries.length })
      : (Array.isArray(step.queries) && isQueryPhase ? tx("flowLookups", { n: 0 }) : "");
    add("refs", tx("ioRefs"), refsVal, isQueryPhase);

    const realModel = isRealModelId(step.model) ? publicText(step.model) : "";
    const routeText = softenCopy(publicText(step.model_route) || (pr ? publicText(pr.model_route) : ""));
    const modelVal = realModel || routeText || (isModelPhase && phase === "prompt_assembly" ? tx("noLlmCall") : "");
    add("model", tx("ioModel"), modelVal, isModelPhase || Boolean(realModel));

    const respVal =
      publicText(step.response) ||
      publicText(step.output) ||
      publicText(step.result) ||
      publicText(step.summary);
    add("response", tx("ioResponse"), respVal, true);

    const ms = finiteOrNull(step.duration_ms);
    add("time", tx("ioTime"), ms !== null && ms >= 0 ? formatDurationMs(ms) : "", true);

    if (readTracePrefs().showTokens) {
      const tokens = formatUsageLine(stepUsage);
      add("tokens", tx("ioTokens"), tokens, Boolean(stepUsage || realModel));
    }
    const errorText = publicText(step.error) || publicText(step.error_message);
    if (errorText) add("error", tx("ioError"), errorText, true);
    else if (state === "failed") add("error", tx("ioError"), tx("ioErrorMissing"), true);
    else if (state === "done") add("error", tx("ioError"), tx("ioNoError"), true);
    else add("error", tx("ioError"), "", true);
    return el("dl", { className: "ed-kv ed-rr-io", "aria-label": tx("ioSummary") }, rows);
  }

  /* 4a. Judgment flow: evidence -> judgment -> response -> verification. Each stage reads only
     recorded events of this turn; a stage with no record is waiting (live) or not recorded.
     Verification reports the answer's evidence state and never an execution result. */
  function createStageFlow(options) {
    const o = options || {};
    const live = Boolean(o.live);
    const targets = o.targets || {};
    const data = {
      steps: [],
      respond: live ? "waiting" : "unknown",
      chars: null,
      verify: null,
      settled: live ? "" : "complete",
    };
    const ids = ["gather", "judge", "respond", "verify"];
    const names = { gather: "flowGather", judge: "flowJudge", respond: "flowRespond", verify: "flowVerify" };
    const nodes = {};
    const root = el("ol", { className: "ed-flow", "data-chat-flow": "", "aria-label": tx("flowLabel") });
    const targetOf = (id) => {
      const node = typeof targets[id] === "function" ? targets[id]() : null;
      return node && !node.hidden ? node : null;
    };
    ids.forEach((id, idx) => {
      const glyph = createStateGlyph("waiting");
      const valueEl = el("span", { className: "ed-flow-value" });
      const noteEl = el("span", { className: "ed-flow-note", hidden: true });
      const stateEl = el("span", { className: "ed-sr" });
      const btn = el("button", { type: "button", className: "ed-flow-btn" }, [
        glyph,
        el("span", { className: "ed-flow-text" }, [
          el("span", { className: "ed-flow-name" }, tx(names[id])),
          valueEl,
          noteEl,
        ]),
        stateEl,
      ]);
      if (id === "verify") btn.setAttribute("title", tx("flowVerifyHint"));
      btn.addEventListener("click", () => {
        const target = targetOf(id);
        if (!target) return;
        if (target.tagName === "DETAILS") target.open = true;
        ids.forEach((other) => nodes[other].btn.removeAttribute("aria-current"));
        btn.setAttribute("aria-current", "true");
        revealNode(target);
        flashContext(target);
      });
      const li = el(
        "li",
        { className: `ed-flow-stage${live && !preferReducedMotion() ? " is-entering" : ""}`, "data-flow-stage": id },
        btn
      );
      if (live) li.style.setProperty("--e", String(idx));
      nodes[id] = { li, btn, glyph, valueEl, noteEl, stateEl, sig: "" };
      root.appendChild(li);
    });

    const aggregate = (list) => {
      const states = list.map((s) => normalizeStatus(s.status));
      if (states.includes("failed")) return "failed";
      if (states.includes("running")) return "running";
      if (states.every((s) => s === "done")) return "done";
      if (states.includes("waiting")) return "waiting";
      return "unknown";
    };

    const compute = () => {
      const idle = data.settled ? "unknown" : "waiting";
      const idleValue = data.settled ? tx("notRecorded") : tx("stateWaiting");
      const out = {};
      const gatherSteps = data.steps.filter((s) => s && Array.isArray(s.queries) && s.queries.length);
      const judgeSteps = data.steps.filter(
        (s) => s && ((s.details && typeof s.details === "object") || (s.prompt && typeof s.prompt === "object"))
      );
      if (gatherSteps.length) {
        const lookups = gatherSteps.reduce((acc, s) => acc + s.queries.length, 0);
        out.gather = { state: aggregate(gatherSteps), value: tx("flowLookups", { n: lookups }) };
      } else out.gather = { state: idle, value: idleValue };
      if (judgeSteps.length) {
        const state = aggregate(judgeSteps);
        const parts = [];
        judgeSteps.forEach((s) => {
          const tier = s.details ? publicText(s.details.tier).toUpperCase() : "";
          const route = softenCopy(s.prompt ? publicText(s.prompt.model_route) : "");
          if (tier && !parts.includes(tier)) parts.push(tier);
          if (route && !parts.includes(route)) parts.push(route);
        });
        out.judge = { state, value: parts.join(" · ") || stateLabel(state) };
      } else out.judge = { state: idle, value: idleValue };
      if (data.respond === "done") {
        out.respond = {
          state: "done",
          value: data.chars === null ? stateLabel("done") : tx("flowChars", { n: data.chars }),
        };
      } else if (data.respond === "running" || data.respond === "failed") {
        out.respond = { state: data.respond, value: stateLabel(data.respond) };
      } else if (data.respond === "aborted") {
        out.respond = { state: "unknown", value: tx("flowInterrupted") };
      } else out.respond = { state: idle, value: idleValue };
      if (data.verify) {
        const measured = data.verify.measurement === "measured";
        const cited = finiteOrNull(data.verify.citations);
        const parts = measured ? [tx("flowMeasured")] : [tx("notMeasured")];
        if (cited !== null) parts.push(tx("flowCited", { n: cited }));
        out.verify = {
          state: measured ? "done" : "unknown",
          value: parts.join(" · "),
          note: guardLabel(data.verify.guard),
        };
      } else out.verify = { state: idle, value: data.settled ? tx("notMeasured") : tx("stateWaiting") };
      return out;
    };

    const render = () => {
      const next = compute();
      ids.forEach((id) => {
        const rec = nodes[id];
        const stage = next[id];
        const enabled = Boolean(targetOf(id));
        const note = stage.note || "";
        const sig = `${stage.state}|${stage.value}|${note}|${enabled ? 1 : 0}`;
        if (rec.sig === sig) return;
        const first = rec.sig === "";
        rec.sig = sig;
        rec.li.setAttribute("data-state", stage.state);
        rec.glyph.setAttribute("data-state", stage.state);
        rec.btn.disabled = !enabled;
        rec.noteEl.textContent = note;
        rec.noteEl.hidden = !note;
        rec.stateEl.textContent = stateLabel(stage.state);
        if (rec.valueEl.textContent !== stage.value) {
          rec.valueEl.textContent = stage.value;
          rec.valueEl.classList.remove("ed-swap");
          if (!first && rec.valueEl.isConnected && !preferReducedMotion() && !document.hidden) {
            void rec.valueEl.offsetWidth;
            rec.valueEl.classList.add("ed-swap");
          }
        }
      });
    };
    render();

    return {
      el: root,
      setSteps(steps) {
        data.steps = Array.isArray(steps) ? steps.slice() : [];
        render();
      },
      setRespond(state, chars) {
        data.respond = String(state || "unknown");
        data.chars = finiteOrNull(chars);
        render();
      },
      setVerify(info) {
        data.verify = info && typeof info === "object" ? info : null;
        render();
      },
      settle(state) {
        data.settled = state === "failed" || state === "aborted" ? state : "complete";
        if (data.settled !== "complete" && (data.respond === "waiting" || data.respond === "running")) {
          data.respond = data.settled;
        }
        render();
      },
      refresh: render,
    };
  }

  /* 4b. Shared presentation atoms for the reference track, sources and run record. */
  const STAGE_FAMILY = {
    ontology_resources: "ontology",
    ontology_links: "ontology",
    incidents: "incidents",
    audit_log: "audit",
  };
  const PANEL_FAMILY = {
    ontology: "ontology",
    "blast-radius": "ontology",
    rules: "rules",
    incidents: "incidents",
    audit: "audit",
    trace: "audit",
    "code-security": "code_security",
    live: "live",
    "hil-queue": "approvals",
  };
  const KIND_SHAPES = {
    ontology: [
      ["circle", { cx: 3.6, cy: 4, r: 1.6 }],
      ["circle", { cx: 12.4, cy: 4, r: 1.6 }],
      ["circle", { cx: 8, cy: 12, r: 1.6 }],
      ["path", { d: "M5.2 4h5.6M4.4 5.4l2.8 5.2M11.6 5.4l-2.8 5.2" }],
    ],
    rules: [["path", { d: "M8 1.8 13 3.6v3.9c0 3.1-2.2 5.4-5 6.7-2.8-1.3-5-3.6-5-6.7V3.6zM5.8 8l1.6 1.6 2.9-3" }]],
    incidents: [["path", { d: "M8 2.2 14.2 13H1.8zM8 6.4v3.1M8 11.3v.01" }]],
    audit: [["path", { d: "M4 1.8h8v12.4l-2-1.1-2 1.1-2-1.1-2 1.1zM6.2 5.4h3.6M6.2 8.2h3.6" }]],
    code_security: [["path", { d: "M8 1.8 13 3.6v3.9c0 3.1-2.2 5.4-5 6.7-2.8-1.3-5-3.6-5-6.7V3.6zM8 5.4v3.2M8 10.6v.01" }]],
    live: [["path", { d: "M1.8 8h2.6l1.6-4 2.6 8 1.7-4h3.9" }]],
    approvals: [
      ["circle", { cx: 6, cy: 5, r: 2.3 }],
      ["path", { d: "M1.8 13.6c0-2.3 1.9-3.8 4.2-3.8 1.3 0 2.4.5 3.1 1.3M10.4 12.4l1.4 1.4 2.6-2.8" }],
    ],
    other: [
      ["ellipse", { cx: 8, cy: 4.2, rx: 4.8, ry: 1.9 }],
      ["path", { d: "M3.2 4.2v7.6c0 1 2.1 1.9 4.8 1.9s4.8-.9 4.8-1.9V4.2M3.2 8c0 1 2.1 1.9 4.8 1.9s4.8-.9 4.8-1.9" }],
    ],
  };

  function kindIcon(family) {
    const name = Object.prototype.hasOwnProperty.call(KIND_SHAPES, family) ? family : "other";
    const svg = svgNode("svg", "", { viewBox: "0 0 16 16", width: 14, height: 14, focusable: "false" });
    KIND_SHAPES[name].forEach(([tag, attrs]) => svg.appendChild(svgNode(tag, "", attrs)));
    return el("span", { className: "ed-kind", "data-family": name, "aria-hidden": "true" }, svg);
  }

  /* One-shot value swap: the text changes, then a finite CSS animation plays once. */
  function swapText(node, text) {
    if (!node) return false;
    const next = String(text == null ? "" : text);
    if (node.textContent === next) return false;
    const first = node.textContent === "";
    node.textContent = next;
    node.classList.remove("ed-swap");
    if (!first && next && node.isConnected && !preferReducedMotion() && !document.hidden) {
      void node.offsetWidth;
      node.classList.add("ed-swap");
    }
    return true;
  }

  /* Entrance stagger: items arriving within 600ms of each other take consecutive delays. */
  function makeStagger() {
    let at = 0;
    let idx = 0;
    return (node) => {
      const now = window.performance && typeof window.performance.now === "function" ? window.performance.now() : Date.now();
      if (now - at > 600) idx = 0;
      at = now;
      node.style.setProperty("--e", String(idx));
      idx += 1;
    };
  }

  /* 4c. Claim <-> evidence linker. Hovering or focusing a citation chip spotlights its source
     row and every answer block that cites it (and the reverse from a source row); selecting one
     opens the exact recorded evidence detail. The verification badge renders only the recorded
     verification and measurement fields; it never implies that an action ran or succeeded. */
  const CITE_BODY_KEYS = ["excerpt", "snippet", "quote", "content", "summary", "detail"];
  const CITE_FACT_KEYS = ["screen", "resource_id", "rule_id", "policy_id", "observed_at", "recorded_at", "source"];
  const CLAIM_SELECTOR = "p, li, td, th, blockquote, h1, h2, h3, h4, h5, h6";

  function createEvidenceLinker(proseWrap, evidenceWrap) {
    let citations = [];
    let measurement = "";
    let verification = null;
    let selected = "";
    let spotted = "";
    let verifyOpen = false;

    const citeId = (c) => (c && typeof c === "object" ? String(c.id != null ? c.id : "") : "");
    const chipsOf = (num) =>
      Array.from(proseWrap.querySelectorAll("[data-cite-ref]")).filter((chip) => chip.getAttribute("data-cite-ref") === num);
    const claimBlocks = (num) => {
      const out = [];
      chipsOf(num).forEach((chip) => {
        const block = chip.closest(CLAIM_SELECTOR) || chip.parentElement;
        if (block && !out.includes(block)) out.push(block);
      });
      return out;
    };
    const rows = () => Array.from(evidenceWrap.querySelectorAll("[data-cite-item]"));
    const rowOf = (num) => rows().find((r) => r.getAttribute("data-cite-item") === num) || null;
    /* Answer blocks that cite at least one delivered source. */
    const linkedClaimCount = () => {
      const ids = new Set(citations.map(citeId).filter(Boolean));
      const blocks = new Set();
      proseWrap.querySelectorAll("[data-cite-ref]").forEach((chip) => {
        if (!ids.has(chip.getAttribute("data-cite-ref"))) return;
        const block = chip.closest(CLAIM_SELECTOR) || chip.parentElement;
        if (block) blocks.add(block);
      });
      return blocks.size;
    };

    const buildDetail = (num) => {
      const c = citations.find((x) => citeId(x) === num) || {};
      const facts = [
        [tx("evKind"), catalogLabel("panel", c.panel_id)],
        [tx("evRef"), textOrUnknown(c.ref_id)],
        [tx("evState"), measurement === "measured" ? tx("evMeasured") : tx("notMeasured")],
      ];
      CITE_FACT_KEYS.forEach((key) => {
        const value = publicText(c[key]);
        if (value) facts.push([tx(`evF_${key}`), readableInstant(value)]);
      });
      const bodies = [];
      CITE_BODY_KEYS.forEach((key) => {
        const value = readableLookupScope(publicText(c[key]));
        if (value && !bodies.includes(value)) bodies.push(value);
      });
      const blocks = claimBlocks(num);
      const children = [
        el(
          "dl",
          { className: "ed-kv" },
          facts.map(([k, v]) => el("div", { className: "ed-kv-row" }, [el("dt", null, k), el("dd", null, v)]))
        ),
        el("div", { className: "ed-eyebrow" }, tx("evBody")),
      ];
      if (bodies.length) bodies.forEach((b) => children.push(el("blockquote", { className: "ed-src-quote" }, b)));
      else children.push(el("p", { className: "ed-src-empty" }, tx("evBodyMissing")));
      children.push(el("div", { className: "ed-eyebrow" }, tx("evClaims", { n: blocks.length })));
      if (blocks.length) {
        children.push(
          el(
            "ol",
            { className: "ed-src-claim-list" },
            blocks.map((block) => {
              const btn = el(
                "button",
                { type: "button", className: "ed-src-claim", "data-i18n-skip": "" },
                String(block.textContent || "").replace(/\s+/g, " ").trim()
              );
              btn.addEventListener("click", () => {
                revealNode(block);
                flashContext(block);
              });
              return el("li", null, btn);
            })
          )
        );
      } else children.push(el("p", { className: "ed-src-empty" }, tx("evNoClaims")));
      return el("div", { className: "ed-src-detail-inner" }, children);
    };

    // <verify-status>
    const humanizeVerifyStatus = (rawStatus) => {
      if (rawStatus === "v_claim_passed" || rawStatus === "verified") return tx("vfPassed");
      if (rawStatus === "v_claim_retried_passed") return tx("vfRetriedPassed");
      if (rawStatus === "fail_closed_verified_evidence") return tx("vfSafeSummary");
      if (rawStatus === "denied_read_only") return tx("vfDenied");
      if (rawStatus === "not-measured" || rawStatus === "not_measured") return tx("notMeasured");
      if (rawStatus === "l0_meta_grounded_ops_unavailable") return tx("vfL0Offline");
      if (rawStatus === "order_prepared") return uiLocale() === "en" ? "Form to confirm" : "양식 확인 필요";
      if (rawStatus === "records_shown") return uiLocale() === "en" ? "Records shown as read" : "조회한 기록 그대로";
      if (rawStatus === "t0_ledger_text") return uiLocale() === "en" ? "Standard answer from records" : "기록으로 만든 정형 답변";
      if (rawStatus === "partial_records") return uiLocale() === "en" ? "Only a part was read" : "일부 기록만 봄";
      if (rawStatus === "unverified") return uiLocale() === "en" ? "Not checked" : "대조하지 않음";
      return rawStatus ? tx("vfMeasured") : tx("notRecorded");
    };
    // </verify-status>

    const humanizeVerifyAuthority = (rawAuth) => {
      const a = String(rawAuth || "").trim().toLowerCase();
      const isEn = uiLocale() === "en";
      if (!a) return tx("notRecorded");
      if (a === "azure-openai-keyless" || a === "azure-openai") {
        return isEn ? "Azure OpenAI (keyless auth)" : "Azure OpenAI (키리스 인증)";
      }
      if (a === "fdai-t0-self-knowledge" || a === "fdai-l0-meta-self-knowledge") {
        return isEn ? "FDAI built-in knowledge (T0)" : "FDAI 내장 지식 (T0)";
      }
      if (a === "rust-axum-runtime" || a === "server-clock") {
        return isEn ? "FDAI operations runtime" : "FDAI 운영 런타임";
      }
      if (a === "postgres-direct") {
        return isEn ? "Local operational ledger" : "로컬 운영 원장";
      }
      return isEn ? "FDAI verification service" : "FDAI 검증 서비스";
    };

    const humanizeVerifyReason = (rawStatus, rawReason, violations) => {
      if (rawReason === "soft_disclosure_annotated") return tx("vfReasonSoft");
      if (rawStatus === "order_prepared") {
        return uiLocale() === "en"
          ? "Nothing was done. The form below is sent only when you send it"
          : "아무것도 실행하지 않았습니다. 아래 양식은 직접 보내야 등록됩니다";
      }
      if (rawStatus === "records_shown" || rawStatus === "t0_ledger_text") {
        return uiLocale() === "en"
          ? "The records are shown without a conclusion of an AI model"
          : "AI 모델의 결론 없이 기록을 보여 줍니다";
      }
      if (rawReason === "no_model_answer") {
        return uiLocale() === "en" ? "No AI model answered this question" : "이 질문에 답한 AI 모델이 없습니다";
      }
      if (rawStatus === "partial_records") {
        return uiLocale() === "en"
          ? "The question could not be analysed, so only a part of the records was read"
          : "질문을 분석하지 못해 일부 기록만 읽었습니다";
      }
      if (rawStatus === "unverified") {
        return uiLocale() === "en"
          ? "The answer was not checked against operational data"
          : "답변을 운영 데이터와 대조하지 않았습니다";
      }
      if (
        rawStatus === "v_claim_retried_passed"
        || rawReason === "v_claim_repaired_on_retry"
        || rawReason === "v_claim_repaired_with_soft_annotation"
        || rawReason === "console_secondary_v_claim_repaired"
      ) {
        return tx("vfReasonRetried");
      }
      if (rawStatus === "fail_closed_verified_evidence") {
        if (Array.isArray(violations) && violations.length) {
          const isEn = uiLocale() === "en";
          const first = String(violations[0] || "");
          const extra = violations.length > 1
            ? (isEn ? ` (+${violations.length - 1} more)` : ` 외 ${violations.length - 1}건`)
            : "";
          if (first.startsWith("hallucinated_identifier:")) {
            const id = first.slice("hallucinated_identifier:".length).trim();
            return isEn
              ? `Excluded an unconfirmed reference (${id})${extra} and showed confirmed data only`
              : `현재 환경에서 확인되지 않은 항목(${id})${extra}이 있어 확인된 데이터만 표시했습니다`;
          }
          if (first.startsWith("numeric_") && first.includes("_mismatch")) {
            return isEn
              ? `Aligned counts to the latest observed summary${extra}`
              : `최신 운영 집계 수치와 다른 표기${extra}가 있어 확인된 수치만 표시했습니다`;
          }
          if (first.startsWith("unmeasured_zero_fabrication")) {
            return isEn
              ? `Avoided showing uncollected cost or metrics as zero${extra}`
              : `아직 수집되지 않은 비용·지표가 0으로 표시되지 않도록 보호했습니다${extra}`;
          }
          if (first.startsWith("absence_contradiction")) {
            return isEn
              ? `Corrected a contradiction about an absent resource${extra} and showed confirmed data only`
              : `현재 환경에 없는 항목을 존재하는 것으로 표현한 부분${extra}이 있어 확인된 데이터만 표시했습니다`;
          }
          if (first.includes("refusal_not_allowed")) {
            return isEn
              ? `Replaced an ungrounded refusal${extra} with confirmed operational data`
              : `확인된 데이터를 인용하지 않은 응답 보류${extra}를 확인된 데이터 요약으로 대체했습니다`;
          }
          if (first === "empty_answer") {
            return isEn
              ? `Replaced an empty draft${extra} with confirmed operational data`
              : `비어 있는 응답 초안${extra}을 확인된 데이터 요약으로 대체했습니다`;
          }
        }
        return tx("vfReasonFallback");
      }
      if (rawStatus === "l0_meta_grounded_ops_unavailable") {
        return uiLocale() === "en"
          ? "Answered from built-in documentation while live operational data is offline"
          : "실시간 운영 데이터가 연결되지 않아 내장 문서 기준으로 안내했습니다";
      }
      if (
        rawStatus === "v_claim_passed"
        || rawStatus === "verified"
        || rawReason === "deterministic_v_claim_verified"
        || rawReason === "azure_openai_grounded"
      ) {
        return tx("vfReasonPassed");
      }
      return rawReason ? tx("vfReasonPassed") : tx("notRecorded");
    };

    const renderBadge = () => {
      const badge = evidenceWrap.querySelector("[data-verify-badge]");
      if (!badge) return;
      const v = verification && typeof verification === "object" ? verification : null;
      const status = v ? publicText(v.status) : "";
      const epistemic = v ? publicText(v.epistemic_mode) : "";
      const reasonCode = v ? publicText(v.reason_code) : "";
      const violations = v && Array.isArray(v.violations_caught) ? v.violations_caught : [];
      const epistemicLabels = {
        observed_fact: tx("vfEpObserved"),
        verified_absence: tx("vfEpAbsence"),
        ontology_inference: tx("vfEpInference"),
        ontology_forecast: tx("vfEpForecast"),
        unmeasured_boundary: tx("vfEpUnmeasured"),
      };
      let tone = "neutral";
      let glyphState = "unknown";
      let label = tx("notMeasured");
      if (status === "v_claim_passed") {
        tone = "verified";
        glyphState = "done";
        const basePassed = reasonCode === "soft_disclosure_annotated" ? tx("vfSoftNoteBadge") : tx("vfPassed");
        label = epistemic && epistemicLabels[epistemic]
          ? `${basePassed} · ${epistemicLabels[epistemic]}`
          : basePassed;
      } else if (status === "v_claim_retried_passed") {
        tone = "verified";
        glyphState = "done";
        label = epistemic && epistemicLabels[epistemic]
          ? `${tx("vfRetriedPassed")} · ${epistemicLabels[epistemic]}`
          : tx("vfRetriedPassed");
      } else if (status === "fail_closed_verified_evidence") {
        tone = "guard";
        glyphState = "done";
        label = tx("vfSafeSummary");
      } else if (status === "l0_meta_grounded_ops_unavailable") {
        tone = "neutral";
        glyphState = "done";
        label = tx("vfL0Offline");
      } else if (status === "verified") {
        tone = "verified";
        glyphState = "done";
        label = tx("vfVerified");
      } else if (status === "denied_read_only") {
        tone = "guard";
        label = tx("vfDenied");
      } else if (status === "not-measured" || status === "not_measured") {
        label = tx("notMeasured");
      } else if (status) {
        label = humanizeVerifyStatus(status);
      } else if (measurement === "measured") {
        tone = "measured";
        label = tx("vfMeasured");
      }
      const claims = linkedClaimCount();
      const parts = [claims ? tx("vfClaims", { n: claims }) : "", tx("vfSources", { n: citations.length })].filter(Boolean);
      const done = v ? finiteOrNull(v.checks_completed) : null;
      const total = v ? finiteOrNull(v.checks_total) : null;
      if (done !== null && total !== null) parts.push(tx("vfChecks", { d: done, t: total }));
      badge.setAttribute("data-tone", tone);
      badge.setAttribute("aria-expanded", verifyOpen ? "true" : "false");
      const glyph = badge.querySelector(".ed-glyph");
      if (glyph) glyph.setAttribute("data-state", glyphState);
      swapText(badge.querySelector("[data-verify-label]"), label);
      const subEl = badge.querySelector("[data-verify-sub]");
      if (subEl) subEl.textContent = parts.join(" · ");

      const panel = evidenceWrap.querySelector("[data-verify-panel]");
      const inner = panel ? panel.firstElementChild : null;
      if (!panel || !inner) return;
      const isPartial = status === "partial_records";
      const facts = isPartial ? [] : [[tx("evState"), measurement === "measured" ? tx("evMeasured") : tx("notMeasured")]];
      const nodes = [];
      if (v) {
        facts.unshift([tx("vfStatus"), humanizeVerifyStatus(status)]);
        facts.push([tx("vfAuthority"), humanizeVerifyAuthority(v.authority)]);
        if (done !== null && total !== null) facts.push([tx("vfChecksLabel"), `${done}/${total}`]);
        facts.push([tx("vfReason"), humanizeVerifyReason(status, reasonCode, violations)]);
        if (Array.isArray(v.failed_claim_ids) && v.failed_claim_ids.length) {
          facts.push([tx("vfFailed"), String(v.failed_claim_ids.length)]);
        }
      }
      nodes.push(
        el(
          "dl",
          { className: "ed-kv" },
          facts.map(([k, val]) => el("div", { className: "ed-kv-row" }, [el("dt", null, k), el("dd", null, val)]))
        )
      );
      const refs = v && Array.isArray(v.evidence_refs) ? v.evidence_refs.map(publicText).filter(Boolean) : [];
      if (v || refs.length) {
        const techChildren = [];
        if (status) techChildren.push(el("li", null, el("code", null, `status=${status}`)));
        if (reasonCode) techChildren.push(el("li", null, el("code", null, `reason=${reasonCode}`)));
        if (v && publicText(v.authority)) {
          techChildren.push(el("li", null, el("code", null, `authority=${publicText(v.authority)}`)));
        }
        if (violations.length) {
          techChildren.push(el("li", null, el("code", null, `checks=${violations.join(", ")}`)));
        }
        refs.forEach((r) => techChildren.push(el("li", null, el("code", null, r))));
        if (techChildren.length) {
          nodes.push(
            el("details", { className: "ed-verify-tech" }, [
              el("summary", { className: "ed-eyebrow" }, tx("vfTechDetails")),
              el("ul", { className: "ed-verify-refs" }, techChildren),
            ])
          );
        }
      }
      if (!v) {
        nodes.push(el("p", { className: "ed-src-empty" }, measurement === "measured" ? tx("vfMeasuredSummary") : tx("vfNoRecord")));
      }
      if (!isPartial) nodes.push(el("p", { className: "ed-verify-hint" }, tx("flowVerifyHint")));
      inner.replaceChildren(...nodes);
      panel.inert = !verifyOpen;
      panel.classList.toggle("is-open", verifyOpen);
    };

    const applySpot = () => {
      proseWrap.querySelectorAll(".is-spot, .is-claim-spot").forEach((n) => n.classList.remove("is-spot", "is-claim-spot"));
      rows().forEach((r) => r.classList.remove("is-spot"));
      proseWrap.toggleAttribute("data-spotting", spotted !== "");
      evidenceWrap.toggleAttribute("data-spotting", spotted !== "");
      if (!spotted) return;
      chipsOf(spotted).forEach((chip) => chip.classList.add("is-spot"));
      claimBlocks(spotted).forEach((block) => block.classList.add("is-claim-spot"));
      const row = rowOf(spotted);
      if (row) row.classList.add("is-spot");
    };
    const spot = (num) => {
      const next = String(num == null ? "" : num);
      if (!next && !spotted) return;
      spotted = next;
      applySpot();
    };

    const apply = () => {
      proseWrap.querySelectorAll("[data-cite-ref]").forEach((chip) => {
        const on = selected !== "" && chip.getAttribute("data-cite-ref") === selected;
        chip.classList.toggle("is-selected", on);
        chip.setAttribute("aria-pressed", on ? "true" : "false");
      });
      proseWrap.querySelectorAll(".is-claim-linked").forEach((n) => n.classList.remove("is-claim-linked"));
      if (selected) claimBlocks(selected).forEach((b) => b.classList.add("is-claim-linked"));
      rows().forEach((row) => {
        const num = row.getAttribute("data-cite-item");
        const on = selected !== "" && num === selected;
        row.classList.toggle("is-open", on);
        const toggle = row.querySelector("[data-cite-toggle]");
        if (toggle) toggle.setAttribute("aria-expanded", on ? "true" : "false");
        const countEl = row.querySelector("[data-cite-claims]");
        const claims = claimBlocks(num).length;
        if (countEl) countEl.textContent = claims ? tx("evClaimCount", { n: claims }) : "";
        const detail = row.querySelector(".ed-src-detail");
        if (!detail) return;
        detail.inert = !on;
        if (on) {
          detail.replaceChildren(buildDetail(num));
          void detail.offsetHeight;
          detail.classList.add("is-open");
        } else detail.classList.remove("is-open");
      });
      renderBadge();
      if (spotted) applySpot();
    };

    const select = (num, origin) => {
      const next = String(num == null ? "" : num);
      selected = origin === "row" && selected === next ? "" : next;
      apply();
      if (!selected) return;
      const row = rowOf(selected);
      if (origin === "row") {
        claimBlocks(selected).forEach(flashContext);
      } else if (row && !evidenceWrap.hidden) {
        revealNode(row);
        flashContext(row);
      }
    };

    const hoverNum = (target) => {
      if (!target || !target.closest) return "";
      const chip = target.closest("[data-cite-ref]");
      if (chip && proseWrap.contains(chip)) return chip.getAttribute("data-cite-ref") || "";
      const row = target.closest("[data-cite-item]");
      if (row && evidenceWrap.contains(row)) return row.getAttribute("data-cite-item") || "";
      return "";
    };
    [proseWrap, evidenceWrap].forEach((host) => {
      host.addEventListener("pointerover", (ev) => spot(hoverNum(ev.target)));
      host.addEventListener("pointerleave", () => spot(""));
      host.addEventListener("focusin", (ev) => spot(hoverNum(ev.target)));
      host.addEventListener("focusout", () => spot(""));
    });

    evidenceWrap.addEventListener("click", (ev) => {
      const target = ev.target && ev.target.closest ? ev.target : null;
      if (!target) return;
      const verifyToggle = target.closest("[data-verify-toggle]");
      if (verifyToggle && evidenceWrap.contains(verifyToggle)) {
        ev.preventDefault();
        verifyOpen = !verifyOpen;
        renderBadge();
        return;
      }
      const toggle = target.closest("[data-cite-toggle]");
      if (!toggle || !evidenceWrap.contains(toggle)) return;
      const row = toggle.closest("[data-cite-item]");
      if (!row) return;
      ev.preventDefault();
      select(row.getAttribute("data-cite-item"), "row");
    });

    return {
      select,
      setData(nextCitations, nextMeasurement) {
        citations = Array.isArray(nextCitations) ? nextCitations : [];
        measurement = String(nextMeasurement || "");
        if (selected && !citations.some((x) => citeId(x) === selected)) selected = "";
        apply();
      },
      /* Recorded `verification` object of the done event (or stored turn); absent stays absent. */
      setVerification(next) {
        verification = next && typeof next === "object" && !Array.isArray(next) ? next : null;
        renderBadge();
      },
      refresh: apply,
      getSelected() {
        return selected;
      },
    };
  }


  const trajectoryWidgetRefs = new Set();
  window.addEventListener("fdai:browser-prefs-change", () => {
    trajectoryWidgetRefs.forEach((ref) => {
      const node = ref.deref();
      if (!node || !node.isConnected || !node.__fdaiTrajectory) {
        trajectoryWidgetRefs.delete(ref);
        return;
      }
      node.__fdaiTrajectory.syncMode();
    });
  });

  /* Run record. One recorded-step model, two presentations chosen by Settings > model call trace:
     - summary (captureModelTrace off): a single-row bar with a mini waterfall and key figures
       that unfolds into per-step summaries.
     - record (captureModelTrace on): the full trajectory timeline with a relative waterfall and
       per-step SQL, public prompt, input/output, model, token and duration panels.
     Bars are placed in recorded order because the events carry durations, not start times. */
  function createTrajectoryWidget(options) {
    const opts = options || {};
    const live = Boolean(opts.live);
    const nowPerf = () => (window.performance && typeof window.performance.now === "function" ? window.performance.now() : Date.now());
    const turnStartedPerf = live ? nowPerf() : 0;
    const stepStartedPerf = new Map();
    const stepsMap = new Map();
    const stepNodes = new Map();
    const detailsEl = el("details", { className: "ed-rr", "data-chat-run-record": "", open: false });
    const stagger = makeStagger();
    let settled = live ? "" : "complete";
    let mode = "";
    let view = null;
    let flowNode = null;
    let liveRafId = 0;
    let lastLivePaintMs = 0;

    const orderedEntries = () =>
      Array.from(stepsMap.entries()).sort((a, b) => (a[1].step || 0) - (b[1].step || 0));
    const orderedSteps = () => orderedEntries().map((entry) => entry[1]);

    const measure = () => {
      const steps = orderedSteps();
      const out = {
        steps,
        total: null,
        knownMs: 0,
        hasMs: false,
        reads: 0,
        done: 0,
        failed: 0,
        prompt: null,
        actualIn: 0,
        actualOut: 0,
        actualCached: 0,
        actualReasoning: 0,
        actualTotal: 0,
        hasActualUsage: false,
        hasT0Only: false,
        models: [],
      };
      steps.forEach((s) => {
        const declared = finiteOrNull(s.total);
        if (declared !== null && declared > 0) out.total = Math.max(out.total || 0, declared);
        const ms = finiteOrNull(s.duration_ms);
        if (ms !== null && ms >= 0) {
          out.knownMs += ms;
          out.hasMs = true;
        }
        if (Array.isArray(s.queries)) out.reads += s.queries.length;
        const state = normalizeStatus(s.status);
        if (state === "done") out.done += 1;
        if (state === "failed") out.failed += 1;
        if (s.prompt && typeof s.prompt === "object") out.prompt = s.prompt;
        if (isRealModelId(s.model)) {
          const mName = publicText(s.model);
          if (mName && !out.models.includes(mName)) out.models.push(mName);
        }
        const u = extractStepUsage(s);
        if (u) {
          out.hasActualUsage = true;
          if (u.input !== null) out.actualIn += u.input;
          if (u.output !== null) out.actualOut += u.output;
          if (u.cached !== null) out.actualCached += u.cached;
          if (u.reasoning !== null) out.actualReasoning += u.reasoning;
          if (u.total !== null) out.actualTotal += u.total;
          else if (u.input !== null || u.output !== null) out.actualTotal += (u.input || 0) + (u.output || 0);
          if (u.tier === "t0" && u.total === 0) out.hasT0Only = true;
        }
      });
      if (out.actualTotal > 0) out.hasT0Only = false;
      return out;
    };

    const stopLiveClock = () => {
      if (liveRafId) {
        window.cancelAnimationFrame(liveRafId);
        liveRafId = 0;
      }
    };

    const buildView = (record) => {
      const glyph = createStateGlyph(settled ? "done" : "running");
      const titleEl = el("span", { className: "ed-rr-title" });
      const sparkEl = el("span", { className: "ed-rr-spark", "aria-hidden": "true" });
      const metricsEl = el("span", { className: "ed-rr-metrics" });
      const factsEl = el("dl", { className: "ed-rr-facts" });
      const flowSlot = record ? el("div", { className: "ed-rr-flow" }) : null;
      const axisEl = record ? el("div", { className: "ed-rr-axis", "aria-hidden": "true", hidden: true }) : null;
      const listEl = el("ol", { className: "ed-rr-steps" });
      const noteEl = record ? null : el("p", { className: "ed-rr-note" }, tx("rrTraceOff"));
      let sparkSig = "";
      let metricSig = "";
      let factSig = "";
      let durationValEl = null;
      let durationFactValEl = null;
      stepNodes.clear();
      if (flowSlot && flowNode) flowSlot.appendChild(flowNode);
      detailsEl.replaceChildren(
        el("summary", { className: "ed-rr-bar" }, [
          glyph,
          el("span", { className: "ed-eyebrow ed-rr-eyebrow" }, tx("runRecord")),
          titleEl,
          sparkEl,
          metricsEl,
          el("span", { className: "ed-chev", "aria-hidden": "true" }),
        ]),
        el("div", { className: "ed-rr-body" }, [factsEl, flowSlot, axisEl, listEl, noteEl])
      );

      const renderStep = (step, animate) => {
        const state = normalizeStatus(step.status);
        const stepNo = finiteOrNull(step.step);
        const fill = el("span", { className: "ed-wf-fill" });
        const wf = el("span", { className: "ed-wf", "aria-hidden": "true" }, fill);
        const durInit =
          state === "running" && live
            ? formatLiveDurationMs(Math.max(0, nowPerf() - (stepStartedPerf.get(String(step.phase || step.step || "")) || turnStartedPerf)))
            : formatDurationMs(step.duration_ms);
        const durEl = el("span", { className: "ed-rr-dur" }, durInit);
        const offEl = el("span", { className: "ed-rr-off", title: tx("offsetOrder") });
        const stepModel = isRealModelId(step.model) ? publicText(step.model) : "";
        const stepUsage = extractStepUsage(step);
        const modelParts = [];
        if (stepModel) modelParts.push(stepModel);
        if (readTracePrefs().showTokens && stepUsage) {
          const isEn = uiLocale() === "en";
          const fmt = (n) => Math.round(n).toLocaleString(isEn ? "en-US" : "ko-KR");
          if (stepUsage.tier === "t0" && stepUsage.total === 0) {
            modelParts.push(tx("noLlmCall"));
          } else if (stepUsage.input !== null || stepUsage.output !== null) {
            modelParts.push(
              isEn
                ? `${stepUsage.input != null ? fmt(stepUsage.input) : "–"}→${stepUsage.output != null ? fmt(stepUsage.output) : "–"} tok`
                : `입력 ${stepUsage.input != null ? fmt(stepUsage.input) : "–"} · 출력 ${stepUsage.output != null ? fmt(stepUsage.output) : "–"}`
            );
          } else if (stepUsage.total !== null) {
            modelParts.push(`${fmt(stepUsage.total)} tok`);
          }
        }
        const modelBadge = modelParts.length
          ? el("span", { className: "ed-rr-step-model", title: modelParts.join(" · ") }, modelParts.join(" · "))
          : null;
        const head = [
          el("span", { className: "ed-rr-num" }, stepNo === null ? "–" : String(stepNo).padStart(2, "0")),
          el("span", { className: "ed-rr-step-title" }, textOrUnknown(softenCopy(step.title) || step.phase)),
          modelBadge,
          el("span", { className: "ed-rr-state", "data-state": state }, stateLabel(state, step.status)),
          offEl,
          durEl,
        ].filter(Boolean);
        let main;
        if (record) {
          main = el("details", { className: "ed-rr-stepd", open: state === "failed" }, [
            el("summary", { className: "ed-rr-step-head" }, head.concat([el("span", { className: "ed-chev", "aria-hidden": "true" }), wf])),
            el("div", { className: "ed-rr-panel" }, [
              buildStepIoNode(step, state),
              el("div", { className: "ed-rr-docs" }, buildTrajectoryStepBodyNodes(step, true)),
            ]),
          ]);
        } else {
          const summary = softenCopy(publicText(step.summary));
          main = el("div", { className: "ed-rr-stepd" }, [
            el("div", { className: "ed-rr-step-head" }, head.concat([wf])),
            summary ? el("p", { className: "ed-rr-step-sum" }, summary) : null,
          ]);
        }
        const node = el(
          "li",
          {
            className: `ed-rr-step${animate ? " is-entering" : ""}`,
            "data-state": state,
            "data-traj-phase": String(step.phase || ""),
          },
          [el("span", { className: "ed-rr-node" }, createStateGlyph(state)), main]
        );
        if (animate) stagger(node);
        return { node, wf, fill, durEl, offEl, state, phaseKey: String(step.phase || step.step || "") };
      };

      /* Mini waterfall (header) and per-step waterfall (body) share one ordered layout. */
      const applyShares = (m) => {
        let offset = 0;
        const segs = [];
        const isLiveStreaming = live && !settled;
        const liveTotalMs = isLiveStreaming ? Math.max(m.knownMs, nowPerf() - turnStartedPerf, 1) : m.knownMs;
        orderedEntries().forEach(([key, step]) => {
          const rec = stepNodes.get(key);
          const ms = finiteOrNull(step.duration_ms);
          const state = normalizeStatus(step.status);
          const known = ms !== null && ms >= 0 && liveTotalMs > 0;
          if (!known) {
            segs.push([state, state === "running" ? "r" : "u", state === "running" ? 18 : 0]);
            if (rec) {
              rec.wf.setAttribute("data-share", state === "running" ? "running" : "unknown");
              rec.fill.style.left = "0%";
              rec.fill.style.width = state === "running" ? "100%" : "0%";
              rec.offEl.textContent = "";
              rec.durEl.removeAttribute("title");
            }
            return;
          }
          const pct = (ms / liveTotalMs) * 100;
          const start = Math.min(98.5, (offset / liveTotalMs) * 100);
          segs.push([state, "k", Math.round(pct * 10) / 10]);
          if (rec) {
            rec.wf.setAttribute("data-share", String(Math.round(pct)));
            rec.fill.style.left = `${start.toFixed(2)}%`;
            rec.fill.style.width = `${Math.min(100 - start, Math.max(1.5, pct)).toFixed(2)}%`;
            rec.offEl.textContent = `+${formatDurationMs(offset)}`;
            rec.durEl.setAttribute("title", tx("shareOrder", { p: Math.round(pct) }));
          }
          offset += ms;
        });
        if (isLiveStreaming) {
          const declaredTotal = m.total && m.total > segs.length ? m.total : Math.max(segs.length + 1, 2);
          const hasRunningSeg = segs.some(([st]) => st === "running");
          const missing = Math.max(0, declaredTotal - segs.length);
          for (let i = 0; i < missing; i += 1) {
            segs.push([!hasRunningSeg && i === 0 ? "running" : "waiting", "p", 16]);
          }
        }
        const sig = stepSignature(segs);
        if (sig !== sparkSig) {
          sparkSig = sig;
          sparkEl.replaceChildren(
            ...segs.map(([state, kind, pct], idx) => {
              const shareAttr = kind === "k" ? "known" : kind === "r" ? "running" : kind === "p" ? "pending" : "unknown";
              const seg = el("span", { className: "ed-rr-spark-seg", "data-state": state, "data-share": shareAttr });
              seg.style.flexGrow = String(kind === "k" ? Math.max(pct, 6) : kind === "r" ? 18 : 10);
              seg.style.setProperty("--i", String(idx));
              return seg;
            })
          );
          sparkEl.hidden = segs.length === 0;
        }
        if (axisEl) {
          axisEl.hidden = !m.hasMs || m.knownMs <= 0;
          if (!axisEl.hidden) {
            const labels = [formatDurationMs(0), formatDurationMs(m.knownMs / 2), formatDurationMs(m.knownMs)];
            if (axisEl.childElementCount !== 3) axisEl.replaceChildren(...labels.map((t) => el("span", null, t)));
            else labels.forEach((t, i) => { axisEl.children[i].textContent = t; });
            axisEl.setAttribute("title", tx("offsetOrder"));
          }
        }
      };

      const paintLiveTick = () => {
        if (!live || settled) {
          stopLiveClock();
          return;
        }
        const now = nowPerf();
        const elapsed = Math.max(0, now - turnStartedPerf);
        const liveLabel = formatLiveDurationMs(elapsed);
        if (durationValEl) durationValEl.textContent = liveLabel;
        if (durationFactValEl) durationFactValEl.textContent = liveLabel;
        stepNodes.forEach((rec) => {
          if (rec.state === "running" && rec.durEl) {
            const st = stepStartedPerf.get(rec.phaseKey) || turnStartedPerf;
            rec.durEl.textContent = formatLiveDurationMs(Math.max(0, now - st));
          }
        });
      };

      const ensureLiveClock = () => {
        if (!live || settled || liveRafId || document.hidden) return;
        const loop = (ts) => {
          liveRafId = 0;
          if (!live || settled || document.hidden || !detailsEl.isConnected) return;
          if (!lastLivePaintMs || ts - lastLivePaintMs >= 80) {
            lastLivePaintMs = ts;
            paintLiveTick();
          }
          liveRafId = window.requestAnimationFrame(loop);
        };
        liveRafId = window.requestAnimationFrame(loop);
      };

      return {
        paintLiveTick,
        ensureLiveClock,
        render(animateNew) {
          const entries = orderedEntries();
          const prefs = readTracePrefs();
          const canAnimate = Boolean(animateNew) && !preferReducedMotion() && !document.hidden;
          const liveKeys = new Set();
          entries.forEach(([key, step], idx) => {
            liveKeys.add(key);
            const sig = `${stepSignature(step)}|${prefs.showTokens ? 1 : 0}`;
            const prev = stepNodes.get(key);
            if (prev && prev.sig === sig) {
              prev.node.style.setProperty("--i", String(idx));
              return;
            }
            const rec = renderStep(step, canAnimate && !prev);
            rec.sig = sig;
            rec.node.style.setProperty("--i", String(idx));
            if (prev) {
              carryOpenState(prev.node, rec.node);
              prev.node.replaceWith(rec.node);
            } else listEl.insertBefore(rec.node, listEl.children[idx] || null);
            stepNodes.set(key, rec);
          });
          Array.from(stepNodes.keys()).forEach((key) => {
            if (liveKeys.has(key)) return;
            stepNodes.get(key).node.remove();
            stepNodes.delete(key);
          });

          const m = measure();
          const count = m.steps.length;
          let state = "running";
          let title = "";
          if (settled === "complete") {
            state = m.failed ? "failed" : "done";
            title = m.failed ? tx("rrSettledFailed", { n: count, f: m.failed }) : tx("rrSettled", { n: count });
          } else if (settled === "failed") {
            state = "failed";
            title = tx("rrFailed", { n: count });
          } else if (settled === "aborted") {
            state = "unknown";
            title = tx("rrAborted", { n: count });
          } else {
            const latest = m.steps[count - 1];
            title = latest ? textOrUnknown(softenCopy(latest.title) || latest.phase) : tx("rrPreparing");
          }
          detailsEl.setAttribute("data-traj-state", state);
          detailsEl.classList.toggle("is-complete", settled === "complete");
          glyph.setAttribute("data-state", state);
          swapText(titleEl, title);

          const isEn = uiLocale() === "en";
          const numLoc = isEn ? "en-US" : "ko-KR";
          const totalLabel = m.total === null ? tx("unknown") : String(m.total);
          const durationLabel = live && !settled
            ? formatLiveDurationMs(Math.max(0, nowPerf() - turnStartedPerf))
            : (m.hasMs ? formatDurationMs(m.knownMs) : tx("unknown"));
          const metrics = [
            ["duration", durationLabel, tx("mDuration")],
            ["reads", String(m.reads), tx("mReads")],
            ["steps", `${m.done}/${totalLabel}`, tx("mSteps")],
          ];
          if (record && prefs.showTokens && m.hasActualUsage) {
            const tokChip = m.hasT0Only ? "0" : Math.round(m.actualTotal).toLocaleString(numLoc);
            metrics.push(["tokens", tokChip, tx("mTokens")]);
          }
          // When live clock is active, avoid rebuilding metricsEl on duration-only changes.
          const structuralSig = stepSignature(metrics.map(([id, v, l]) => [id, id === "duration" && live && !settled ? "__live__" : v, l]));
          if (structuralSig !== metricSig) {
            metricSig = structuralSig;
            durationValEl = null;
            metricsEl.replaceChildren(
              ...metrics.map(([id, value, label]) => {
                const bEl = el("b", null, value);
                if (id === "duration") durationValEl = bEl;
                return el("span", { className: "ed-rr-metric", "data-metric": id }, [bEl, el("small", null, label)]);
              })
            );
          } else if (durationValEl) {
            durationValEl.textContent = durationLabel;
          }

          if (factsEl) {
            const actualTokLabel = m.hasActualUsage
              ? (m.hasT0Only
                  ? (isEn ? "0 (No LLM call)" : "0 (LLM 미호출)")
                  : formatUsageLine({
                      input: m.actualIn,
                      output: m.actualOut,
                      cached: m.actualCached > 0 ? m.actualCached : null,
                      reasoning: m.actualReasoning > 0 ? m.actualReasoning : null,
                      total: m.actualTotal,
                      tier: "",
                    }))
              : tx("notMeasured");
            const modelsLabel = m.models.length
              ? m.models.join(" · ")
              : (m.hasT0Only ? tx("noLlmCall") : textOrUnknown(softenCopy(m.prompt ? m.prompt.model_route : "")));
            const facts = [
              ["steps", tx("factSteps"), `${m.done}/${totalLabel}`],
              ["duration", tx("factDuration"), durationLabel],
              ["reads", tx("factReads"), tx("countItems", { n: m.reads })],
            ];
            if (record) {
              if (prefs.showTokens) facts.push(["tokens", tx("factTokens"), actualTokLabel]);
              facts.push(["models", tx("factModels"), modelsLabel]);
              const guardStep = m.steps.find((s) => s.details && typeof s.details === "object" && s.details.policy_guard);
              facts.push(["exec", tx("factExecution"), guardLabel(guardStep ? guardStep.details.policy_guard : "")]);
            }
            const nextFactSig = stepSignature(facts.map(([id, l, v]) => [id, l, id === "duration" && live && !settled ? "__live__" : v]));
            if (nextFactSig !== factSig) {
              factSig = nextFactSig;
              durationFactValEl = null;
              factsEl.replaceChildren(
                ...facts.map(([id, label, value], idx) => {
                  const ddEl = el("dd", null, value);
                  if (id === "duration") durationFactValEl = ddEl;
                  const fact = el("div", { className: "ed-rr-fact" }, [el("dt", null, label), ddEl]);
                  fact.style.setProperty("--i", String(idx));
                  return fact;
                })
              );
            } else if (durationFactValEl) {
              durationFactValEl.textContent = durationLabel;
            }
          }

          applyShares(m);
          if (live && !settled) ensureLiveClock();
          else stopLiveClock();
        },
      };
    };

    /* Settings toggle: the same recorded steps re-render in the other presentation at once. */
    const applyMode = () => {
      const prefs = readTracePrefs();
      const next = prefs.runRecord ? "record" : "summary";
      if (next !== mode) {
        const switching = mode !== "";
        mode = next;
        detailsEl.setAttribute("data-traj-mode", mode);
        view = buildView(mode === "record");
        if (!switching) detailsEl.open = mode === "record" ? !prefs.collapsed : false;
        else if (mode === "record" && !prefs.collapsed) detailsEl.open = true;
        if (switching && detailsEl.isConnected && !preferReducedMotion() && !document.hidden) {
          detailsEl.classList.remove("ed-mode-swap");
          void detailsEl.offsetWidth;
          detailsEl.classList.add("ed-mode-swap");
        }
      }
      view.render(false);
    };
    applyMode();

    const onVisibility = () => {
      if (!live || settled) return;
      if (document.hidden) stopLiveClock();
      else if (view) {
        view.paintLiveTick();
        view.ensureLiveClock();
      }
    };
    if (live) {
      document.addEventListener("visibilitychange", onVisibility);
    }

    const cleanupLive = () => {
      stopLiveClock();
      if (live) document.removeEventListener("visibilitychange", onVisibility);
    };

    const widget = {
      el: detailsEl,
      upsertStep(step) {
        if (!step || typeof step !== "object") return;
        const key = String(step.phase || step.step || stepsMap.size);
        if (normalizeStatus(step.status) === "running" && !stepStartedPerf.has(key)) {
          stepStartedPerf.set(key, nowPerf());
        }
        stepsMap.set(key, step);
        view.render(true);
      },
      setAll(steps, completed) {
        if (!Array.isArray(steps) || !steps.length) return;
        stepsMap.clear();
        steps.forEach((s, idx) => {
          if (!s || typeof s !== "object") return;
          stepsMap.set(String(s.phase || s.step || idx), s);
        });
        if (completed) {
          settled = "complete";
          cleanupLive();
        }
        view.render(false);
      },
      complete() {
        settled = "complete";
        cleanupLive();
        view.render(false);
      },
      /* Terminal state for an interrupted turn. */
      settle(state) {
        settled = state === "failed" || state === "aborted" ? state : "complete";
        cleanupLive();
        view.render(false);
      },
      getSteps() {
        return orderedSteps();
      },
      /* The judgment-flow strip lives inside the full record; the summary bar stays one row. */
      setFlow(node) {
        flowNode = node instanceof Node ? node : null;
        const slot = detailsEl.querySelector(".ed-rr-flow");
        if (slot && flowNode) slot.replaceChildren(flowNode);
      },
      syncMode: applyMode,
    };
    detailsEl.__fdaiTrajectory = widget;
    if (typeof window.WeakRef === "function") trajectoryWidgetRefs.add(new window.WeakRef(detailsEl));
    return widget;
  }

  /* 4c. Live reference track: what the answer is reading, as each recorded lookup arrives.
     Chips come from the `queries` of trajectory events and family tallies from those lookups
     plus the recorded citations. A lookup has no status of its own, so it shows the recorded
     status of the step that ran it. Nothing here is inferred or defaulted. */
  function createReferenceRail(options) {
    const live = Boolean(options && options.live);
    const items = new Map();
    const famOrder = [];
    const famNodes = new Map();
    const cited = new Map();
    const stagger = makeStagger();
    let state = live ? "streaming" : "complete";
    let activity = "";
    let activityFromStepEvent = false;
    let citedCount = null;
    let selectedKey = "";
    let focusFamily = "";
    let collapsed = !live;
    let userToggled = false;

    const glyph = createStateGlyph(live ? "running" : "done");
    const titleEl = el("span", { className: "ed-refs-title" });
    const activityEl = el("span", { className: "ed-refs-activity" });
    const tallyEl = el("span", { className: "ed-refs-tally" });
    const toggleBtn = el("button", { type: "button", className: "ed-refs-toggle", "aria-expanded": String(!collapsed) }, [
      glyph,
      titleEl,
      activityEl,
      tallyEl,
      el("span", { className: "ed-chev", "aria-hidden": "true" }),
    ]);
    const famsEl = el("div", { className: "ed-refs-fams", role: "group", hidden: true });
    const chipsEl = el("ul", { className: "ed-refs-chips" });
    const cardEl = el("div", { className: "ed-refs-card" });
    const drawerEl = el("div", { className: "ed-refs-drawer" }, cardEl);
    const emptyEl = el("p", { className: "ed-refs-empty", hidden: true });
    const bodyEl = el("div", { className: "ed-refs-body" }, el("div", { className: "ed-refs-body-inner" }, [chipsEl, drawerEl, emptyEl]));
    const root = el("section", { className: "ed-refs", "data-chat-refs": "" }, [toggleBtn, famsEl, bodyEl]);

    const GLYPH_BY_STATE = { streaming: "running", complete: "done", failed: "failed", aborted: "unknown" };
    const canAnimate = () => live && state === "streaming" && !preferReducedMotion() && !document.hidden;

    const renderFams = () => {
      famOrder.forEach((family) => {
        let rec = famNodes.get(family);
        if (!rec) {
          const countEl = el("span", { className: "ed-fam-count" });
          const citeEl = el("span", { className: "ed-fam-cited", hidden: true });
          const node = el(
            "button",
            { type: "button", className: `ed-fam${canAnimate() ? " is-entering" : ""}`, "data-family": family, "aria-pressed": "false" },
            [kindIcon(family), el("span", { className: "ed-fam-name" }, tx(`fam_${family}`)), countEl, citeEl]
          );
          stagger(node);
          rec = { node, countEl, citeEl };
          famNodes.set(family, rec);
          famsEl.appendChild(node);
        }
        let lookups = 0;
        items.forEach((it) => {
          if (it.family === family) lookups += 1;
        });
        const citedHere = cited.get(family) || 0;
        rec.countEl.hidden = lookups === 0;
        swapText(rec.countEl, lookups ? String(lookups) : "");
        rec.citeEl.hidden = citedHere === 0;
        swapText(rec.citeEl, citedHere ? tx("famCited", { n: citedHere }) : "");
        rec.node.setAttribute("aria-pressed", focusFamily === family ? "true" : "false");
      });
      famsEl.hidden = famOrder.length === 0;
      if (focusFamily) root.setAttribute("data-focus-family", focusFamily);
      else root.removeAttribute("data-focus-family");
      items.forEach((it) => {
        it.node.classList.toggle("is-dim", focusFamily !== "" && it.family !== focusFamily);
      });
    };

    const renderCard = () => {
      const it = selectedKey ? items.get(selectedKey) : null;
      items.forEach((entry, key) => {
        const btn = entry.node.querySelector("[data-ref-key]");
        if (btn) btn.setAttribute("aria-expanded", key === selectedKey ? "true" : "false");
      });
      if (!it) {
        drawerEl.classList.remove("is-open");
        return;
      }
      const q = it.q;
      const summary = softenCopy(publicText(q.summary));
      const facts = [
        [tx("refRows"), formatCount(q.row_count)],
        [tx("ioTime"), formatDurationMs(q.duration_ms)],
        [tx("refStep"), textOrUnknown(it.stepTitle)],
