/* FDAI Console v4 — Unified High-Speed Streaming Chat Engine, Trajectory Inspector & XSS-Safe Markdown Renderer.
   Shared by both the dedicated /chat 3-pane Command Deck and the global right chat sidebar across all 65 panels.
   Invariants:
   - Zero innerHTML / outerHTML for untrusted/API content (pure createElement + textContent).
   - User questions: subtle neutral fill; Agent replies: completely transparent (no card/box background).
   - Zero colored left/top accent borders/rails.
   - ChatGPT-smooth requestAnimationFrame high-speed token streaming + skeleton pre-render before first token.
   - Full Trajectory visibility down to executed ontology SQL queries and assembled grounding/system/user prompts. */
(function () {
  "use strict";

  const MAX_PROMPT_CHARS = 4096;
  const MAX_SSE_BUFFER_CHARS = 512 * 1024;

  function safeInternalHref(raw, fallback) {
    const fb = fallback || "/overview/dashboard";
    const s = String(raw || "").trim();
    if (!s || !s.startsWith("/") || s.startsWith("//") || /[\u0000-\u001f\u007f]/.test(s)) {
      return fb;
    }
    return s;
  }

  function safeAssetSrc(raw, fallback) {
    const fb = fallback || "/agent-icons/bragi.svg";
    const s = String(raw || "").trim();
    if (
      !s ||
      s.includes("..") ||
      /[\u0000-\u001f\u007f]/.test(s) ||
      (!s.startsWith("/agent-icons/") && !s.startsWith("/azure-icons/")) ||
      (!s.endsWith(".svg") && !s.endsWith(".png"))
    ) {
      return fb;
    }
    return s;
  }

  function preferReducedMotion() {
    if (document.documentElement.getAttribute("data-reduced-motion") === "true") return true;
    return Boolean(window.matchMedia && window.matchMedia("(prefers-reduced-motion: reduce)").matches);
  }

  function el(tag, attrs, children) {
    const node = document.createElement(tag);
    if (attrs && typeof attrs === "object") {
      Object.entries(attrs).forEach(([k, v]) => {
        if (v === null || v === undefined || v === false) return;
        if (k === "className") node.className = String(v);
        else if (k === "hidden") node.hidden = Boolean(v);
        else if (k === "open") node.open = Boolean(v);
        else if (k === "value") node.value = String(v);
        else if (k === "textContent") node.textContent = String(v);
        else if (k === "style" && typeof v === "string") node.setAttribute("style", v);
        else if (v === true) node.setAttribute(k, "");
        else node.setAttribute(k, String(v));
      });
    }
    if (children !== undefined && children !== null) {
      const list = Array.isArray(children) ? children : [children];
      list.forEach((child) => {
        if (child === null || child === undefined || child === false) return;
        if (child instanceof Node) node.appendChild(child);
        else node.appendChild(document.createTextNode(String(child)));
      });
    }
    return node;
  }

  function makeBadge(toneClass, text, withDot, extraAttrs) {
    const attrs = Object.assign({ className: `cs-badge ${toneClass || "tone-neutral"}` }, extraAttrs || {});
    return el("span", attrs, [withDot !== false ? el("span", { className: "cs-dot" }) : null, String(text ?? "")]);
  }

  function setBadge(badgeEl, toneClass, text, withDot) {
    if (!badgeEl) return;
    const wantDot = withDot !== false;
    const streaming = badgeEl.classList.contains("fdai-live-streaming");
    badgeEl.className = `cs-badge ${toneClass || "tone-neutral"}${streaming ? " fdai-live-streaming" : ""}`;
    const nodes = [];
    if (wantDot) nodes.push(el("span", { className: "cs-dot" }));
    nodes.push(document.createTextNode(String(text ?? "")));
    badgeEl.replaceChildren(...nodes);
  }

  function buildDeepLink(panelId, itemId) {
    const cleanItem = itemId == null ? "" : String(itemId).trim();
    if (panelId && window.fdaiV4Selection && typeof window.fdaiV4Selection.buildItemUrl === "function") {
      return safeInternalHref(window.fdaiV4Selection.buildItemUrl(panelId, cleanItem), "/overview/dashboard");
    }
    const map = {
      ontology: "/governance/ontology",
      "blast-radius": "/governance/blast-radius",
      rules: "/governance/rules",
      incidents: "/operations/incidents",
      "hil-queue": "/operations/hil-queue",
      live: "/operations/live",
      "conversation-delivery": "/operations/conversation-delivery",
      audit: "/evidence/audit",
      trace: "/evidence/trace",
      "command-deck-chat": "/chat",
    };
    const base = map[panelId] || "/overview/dashboard";
    return cleanItem ? safeInternalHref(`${base}?item=${encodeURIComponent(cleanItem)}`, base) : base;
  }

  function localClockShort(isoOrMs) {
    if (window.fdaiV4Humanize && typeof window.fdaiV4Humanize.localClock === "function") {
      return window.fdaiV4Humanize.localClock(isoOrMs || Date.now()).slice(0, 5);
    }
    const d = isoOrMs ? new Date(isoOrMs) : new Date();
    if (Number.isNaN(d.getTime())) return "--:--";
    return `${String(d.getHours()).padStart(2, "0")}:${String(d.getMinutes()).padStart(2, "0")}`;
  }

  function copyWithFeedback(text, btn, defaultLabel) {
    const reset = () => {
      window.setTimeout(() => {
        if (btn) btn.textContent = defaultLabel;
      }, 1300);
    };
    if (navigator.clipboard && typeof navigator.clipboard.writeText === "function") {
      navigator.clipboard
        .writeText(String(text || ""))
        .then(() => {
          if (btn) btn.textContent = "복사됨";
          reset();
        })
        .catch(() => {
          if (btn) btn.textContent = "복사 불가";
          reset();
        });
    } else if (btn) {
      btn.textContent = "복사 불가";
      reset();
    }
  }

  const Shimmer = {
    border(n, ms) {
      if (n && window.fdaiV4Shimmer?.border) window.fdaiV4Shimmer.border(n, ms);
    },
    bg(n, ms) {
      if (n && window.fdaiV4Shimmer?.bg) window.fdaiV4Shimmer.bg(n, ms);
    },
    pulse(n, ms) {
      if (n && window.fdaiV4Shimmer?.pulse) window.fdaiV4Shimmer.pulse(n, ms);
    },
    markStreaming(n, on) {
      if (n && window.fdaiV4Shimmer?.markStreaming) window.fdaiV4Shimmer.markStreaming(n, on);
    },
  };

  /* 1. XSS-Safe Inline & Block Markdown Renderer (DOM APIs only) */
  function appendInlineMarkdown(parent, text, onCitationClick) {
    const src = String(text || "");
    const tokenRe = /(\*\*[^*]+\*\*|`[^`]+`|\[\d+\])/g;
    let lastIdx = 0;
    let match;
    while ((match = tokenRe.exec(src)) !== null) {
      if (match.index > lastIdx) {
        parent.appendChild(document.createTextNode(src.slice(lastIdx, match.index)));
      }
      const tok = match[0];
      if (tok.startsWith("**") && tok.endsWith("**")) {
        parent.appendChild(el("strong", null, tok.slice(2, -2)));
      } else if (tok.startsWith("`") && tok.endsWith("`")) {
        parent.appendChild(el("code", { className: "chat-inline-code" }, tok.slice(1, -1)));
      } else if (tok.startsWith("[") && tok.endsWith("]")) {
        const num = tok.slice(1, -1);
        const chip = el("button", {
          type: "button",
          className: "cite-chip",
          "data-cite-ref": num,
          "aria-label": `근거 출처 ${num} 보기`,
        }, tok);
        if (typeof onCitationClick === "function") {
          chip.addEventListener("click", () => onCitationClick(num));
        }
        parent.appendChild(chip);
      }
      lastIdx = tokenRe.lastIndex;
    }
    if (lastIdx < src.length) {
      parent.appendChild(document.createTextNode(src.slice(lastIdx)));
    }
  }

  function renderMarkdownToNode(container, markdownText, opts) {
    if (!container) return;
    const o = opts || {};
    const raw = String(markdownText || "").replace(/\r\n/g, "\n");
    const lines = raw.split("\n");
    const frag = document.createDocumentFragment();
    let i = 0;

    while (i < lines.length) {
      const line = lines[i];
      const trimmed = line.trim();
      if (!trimmed) {
        i += 1;
        continue;
      }

      // Fenced code block ```
      if (trimmed.startsWith("```")) {
        const lang = trimmed.slice(3).trim() || "code";
        const codeLines = [];
        i += 1;
        while (i < lines.length && !lines[i].trim().startsWith("```")) {
          codeLines.push(lines[i]);
          i += 1;
        }
        if (i < lines.length) i += 1;
        const codeText = codeLines.join("\n");
        const copyBtn = el("button", { type: "button", className: "cs-btn cs-btn-sm chat-code-copy" }, "복사");
        copyBtn.addEventListener("click", () => copyWithFeedback(codeText, copyBtn, "복사"));
        frag.appendChild(
          el("div", { className: "chat-code-block" }, [
            el("div", { className: "chat-code-head" }, [
              el("span", { className: "cell-mono" }, lang),
              copyBtn,
            ]),
            el("pre", null, el("code", null, codeText)),
          ])
        );
        continue;
      }

      // Headings ## / ### / ####
      const headMatch = trimmed.match(/^(#{2,4})\s+(.+)$/);
      if (headMatch) {
        const level = Math.min(4, Math.max(2, headMatch[1].length));
        const hEl = el(`h${level + 1}`, { className: `chat-md-h chat-md-h${level}` });
        appendInlineMarkdown(hEl, headMatch[2], o.onCitationClick);
        frag.appendChild(hEl);
        i += 1;
        continue;
      }

      // Markdown table
      if (trimmed.startsWith("|") && i + 1 < lines.length && /^\|\s*[-:]+/.test(lines[i + 1].trim())) {
        const parseRow = (r) =>
          r
            .trim()
            .replace(/^\|/, "")
            .replace(/\|$/, "")
            .split("|")
            .map((c) => c.trim());
        const headers = parseRow(trimmed);
        i += 2; // skip header + separator
        const bodyRows = [];
        while (i < lines.length && lines[i].trim().startsWith("|")) {
          bodyRows.push(parseRow(lines[i]));
          i += 1;
        }
        const thead = el(
          "thead",
          null,
          el(
            "tr",
            null,
            headers.map((h) => {
              const th = el("th");
              appendInlineMarkdown(th, h, o.onCitationClick);
              return th;
            })
          )
        );
        const tbody = el(
          "tbody",
          null,
          bodyRows.map((row) =>
            el(
              "tr",
              null,
              headers.map((hText, colIdx) => {
                const td = el("td", { "data-label": String(hText || "") });
                appendInlineMarkdown(td, row[colIdx] || "—", o.onCitationClick);
                return td;
              })
            )
          )
        );
        frag.appendChild(el("div", { className: "chat-md-table-wrap" }, el("table", { className: "chat-md-table" }, [thead, tbody])));
        continue;
      }

      // Unordered list
      if (/^[-*]\s+/.test(trimmed)) {
        const ul = el("ul", { className: "chat-md-list" });
        while (i < lines.length && /^[-*]\s+/.test(lines[i].trim())) {
          const li = el("li");
          appendInlineMarkdown(li, lines[i].trim().replace(/^[-*]\s+/, ""), o.onCitationClick);
          ul.appendChild(li);
          i += 1;
        }
        frag.appendChild(ul);
        continue;
      }

      // Ordered list
      if (/^\d+\.\s+/.test(trimmed)) {
        const ol = el("ol", { className: "chat-md-list" });
        while (i < lines.length && /^\d+\.\s+/.test(lines[i].trim())) {
          const li = el("li");
          appendInlineMarkdown(li, lines[i].trim().replace(/^\d+\.\s+/, ""), o.onCitationClick);
          ol.appendChild(li);
          i += 1;
        }
        frag.appendChild(ol);
        continue;
      }

      // Paragraph (accumulate consecutive plain lines; guaranteed to consume at least 1 line even on partial streaming tokens)
      const isTableStartAt = (idx) =>
        idx < lines.length &&
        lines[idx].trim().startsWith("|") &&
        idx + 1 < lines.length &&
        /^\|\s*[-:]+/.test(lines[idx + 1].trim());

      const paraLines = [];
      while (
        i < lines.length &&
        lines[i].trim() &&
        !lines[i].trim().startsWith("```") &&
        !/^(#{2,4})\s+/.test(lines[i].trim()) &&
        !/^[-*]\s+/.test(lines[i].trim()) &&
        !/^\d+\.\s+/.test(lines[i].trim()) &&
        !isTableStartAt(i)
      ) {
        paraLines.push(lines[i].trim());
        i += 1;
      }
      if (!paraLines.length && i < lines.length) {
        paraLines.push(lines[i].trim());
        i += 1;
      }
      const p = el("p");
      appendInlineMarkdown(p, paraLines.join(" "), o.onCitationClick);
      frag.appendChild(p);
    }

    if (o.streaming) {
      const caret = el("span", { className: "chat-stream-caret", "aria-hidden": "true" });
      const lastBlock = frag.lastElementChild;
      if (lastBlock && (lastBlock.tagName === "P" || lastBlock.classList.contains("chat-md-h"))) {
        lastBlock.appendChild(caret);
      } else {
        frag.appendChild(caret);
      }
    }

    container.replaceChildren(frag);
  }

  /* 2. Skeleton Pre-Render Component (neutral shimmer bars before first token) */
  function createAnswerSkeleton() {
    return el("div", { className: "chat-skeleton-wrap", "aria-label": "응답 준비 중", role: "status" }, [
      el("div", { className: "cs-skeleton chat-skel-line", style: "width:84%;height:14px" }),
      el("div", { className: "cs-skeleton chat-skel-line", style: "width:96%;height:14px" }),
      el("div", { className: "cs-skeleton chat-skel-line", style: "width:68%;height:14px" }),
    ]);
  }

  /* 3. ChatGPT-Smooth 60fps High-Speed Token Stream Buffer */
  function createSmoothStreamBuffer(proseNode, scrollerNode, onCitationClick) {
    let targetText = "";
    let displayedLen = 0;
    let rafId = null;
    let active = true;
    let aborted = false;
    let firstChunkReceived = false;
    let lastRenderTs = 0;
    let drainResolvers = [];

    const resolveDrainers = () => {
      const list = drainResolvers;
      drainResolvers = [];
      list.forEach((fn) => {
        try { fn(); } catch (_e) {}
      });
    };

    const scrollIfNearBottom = () => {
      if (!scrollerNode) return;
      const nearBottom = scrollerNode.scrollHeight - scrollerNode.scrollTop - scrollerNode.clientHeight < 180;
      if (nearBottom) scrollerNode.scrollTop = scrollerNode.scrollHeight;
    };

    const advanceStep = (remaining, finishing) => {
      if (preferReducedMotion()) return remaining;
      // ChatGPT-fast buttery cadence (~700-1300 chars/sec at 60fps), never sluggish & never instant-pop
      const minStep = finishing ? 10 : 6;
      const maxStep = finishing ? 24 : 18;
      const proportional = Math.ceil(remaining * (finishing ? 0.14 : 0.18));
      let step = Math.min(remaining, Math.max(minStep, Math.min(maxStep, proportional)));
      // Gently snap forward 1-3 chars to complete a word boundary when near whitespace
      const endPos = displayedLen + step;
      if (endPos < targetText.length) {
        const look = targetText.slice(endPos, endPos + 4);
        const ws = look.search(/[\s\n.,·]/);
        if (ws > 0 && ws <= 3) step += ws;
      }
      return Math.min(remaining, step);
    };

    const renderFrame = (ts) => {
      rafId = null;
      if (aborted) {
        resolveDrainers();
        return;
      }
      const remaining = targetText.length - displayedLen;
      if (remaining > 0) {
        displayedLen += advanceStep(remaining, !active);
        const doneNow = !active && displayedLen >= targetText.length;
        if (!lastRenderTs || ts - lastRenderTs >= 22 || doneNow) {
          lastRenderTs = ts;
          renderMarkdownToNode(proseNode, targetText.slice(0, displayedLen), {
            streaming: !doneNow,
            onCitationClick,
          });
          scrollIfNearBottom();
        }
        if (displayedLen < targetText.length) {
          rafId = window.requestAnimationFrame(renderFrame);
        } else if (!active) {
          renderMarkdownToNode(proseNode, targetText, { streaming: false, onCitationClick });
          scrollIfNearBottom();
          resolveDrainers();
        }
      } else if (!active) {
        if (firstChunkReceived || targetText.length > 0) {
          renderMarkdownToNode(proseNode, targetText, { streaming: false, onCitationClick });
          scrollIfNearBottom();
        }
        resolveDrainers();
      }
    };

    return {
      push(chunk) {
        if (aborted) return;
        const s = String(chunk || "");
        if (!s) return;
        firstChunkReceived = true;
        targetText += s;
        if (!rafId) {
          rafId = window.requestAnimationFrame(renderFrame);
        }
      },
      finish(finalAnswer) {
        active = false;
        if (aborted) return Promise.resolve();
        if (typeof finalAnswer === "string" && finalAnswer.length >= targetText.length) {
          targetText = finalAnswer;
          if (finalAnswer.length > 0) firstChunkReceived = true;
        }
        if (preferReducedMotion() || displayedLen >= targetText.length) {
          if (rafId) {
            window.cancelAnimationFrame(rafId);
            rafId = null;
          }
          displayedLen = targetText.length;
          renderMarkdownToNode(proseNode, targetText, { streaming: false, onCitationClick });
          scrollIfNearBottom();
          resolveDrainers();
          return Promise.resolve();
        }
        return new Promise((resolve) => {
          drainResolvers.push(resolve);
          if (!rafId) {
            rafId = window.requestAnimationFrame(renderFrame);
          }
        });
      },
      abort(fallbackMsg) {
        aborted = true;
        active = false;
        if (rafId) {
          window.cancelAnimationFrame(rafId);
          rafId = null;
        }
        const shown = targetText.slice(0, displayedLen) || fallbackMsg || "";
        renderMarkdownToNode(proseNode, shown, { streaming: false, onCitationClick });
        resolveDrainers();
      },
      getText() {
        return targetText;
      },
      hasContent() {
        return firstChunkReceived;
      },
    };
  }

  /* 4. Detailed Interactive Trajectory Accordion (Ontology SQL Queries + Prompts) */
  function buildCodeDisclosure(label, codeText, metaText) {
    const copyBtn = el("button", { type: "button", className: "cs-btn cs-btn-sm chat-code-copy" }, "복사");
    copyBtn.addEventListener("click", (ev) => {
      ev.preventDefault();
      ev.stopPropagation();
      copyWithFeedback(codeText, copyBtn, "복사");
    });
    return el("details", { className: "traj-sub-details" }, [
      el("summary", null, [
        el("span", { className: "traj-sub-label" }, label),
        el("span", { className: "traj-sub-right" }, [
          metaText ? el("span", { className: "cell-mono traj-sub-meta" }, metaText) : null,
          copyBtn,
        ]),
      ]),
      el("pre", { className: "traj-code-pre" }, el("code", null, String(codeText || ""))),
    ]);
  }

  /* Shared step body (summary, pills, SQL, prompt). `strict` renders a missing row count or
     duration as the explicit unknown label instead of the legacy zero default. */
  function buildTrajectoryStepBodyNodes(step, strict) {
    const summary = String(step.summary || "");


    const bodyNodes = [];
    if (summary) {
      bodyNodes.push(el("p", { className: "traj-step-summary" }, summary));
    }

    // Intent & Scope details
    if (step.details && typeof step.details === "object") {
      const d = step.details;
      const pills = [];
      if (d.intent) pills.push(`의도: ${d.intent}`);
      if (d.tier) pills.push(`티어: ${String(d.tier).toUpperCase()}`);
      if (d.mode) pills.push(`모드: ${d.mode === "discussion" ? "에이전트 토론" : "운영자"}`);
      if (Array.isArray(d.keywords) && d.keywords.length) {
        pills.push(`키워드: ${d.keywords.join(", ")}`);
      }
      if (d.policy_guard) {
        pills.push(d.policy_guard === "read_only_mutation_blocked" ? "정책 가드: 변경 차단" : "정책 가드: 조회 전용");
      }
      if (pills.length) {
        bodyNodes.push(
          el(
            "div",
            { className: "traj-pill-row" },
            pills.map((p) => el("span", { className: "traj-pill" }, p))
          )
        );
      }
    }

    // Ontology / Policy / Audit SQL Queries
    if (Array.isArray(step.queries) && step.queries.length) {
      step.queries.forEach((q) => {
        const meta = strict
          ? `${formatCount(q.row_count)} · ${formatDurationMs(q.duration_ms)}`
          : `${q.row_count ?? 0}건 · ${q.duration_ms ?? 0}ms`;
        bodyNodes.push(
          buildCodeDisclosure(`SQL · ${q.title || q.stage || "온톨로지 조회"}`, q.sql || "", meta)
        );
      });
    }

    // Prompt Assembly (System Prompt + Grounding Context + User Prompt)
    if (step.prompt && typeof step.prompt === "object") {
      const pr = step.prompt;
      const pills = [];
      if (pr.model_route) pills.push(String(pr.model_route));
      if (pr.estimated_tokens) pills.push(`추정 ~${pr.estimated_tokens} 토큰`);
      if (pr.history_turns != null) pills.push(`이전 대화 ${pr.history_turns}턴`);
      if (pills.length) {
        bodyNodes.push(
          el(
            "div",
            { className: "traj-pill-row" },
            pills.map((p) => el("span", { className: "traj-pill" }, p))
          )
        );
      }
      if (pr.system_prompt) {
        bodyNodes.push(buildCodeDisclosure("System Prompt (안전 경계 · 그라운딩 규칙)", pr.system_prompt, "system"));
      }
      if (pr.grounding_context) {
        bodyNodes.push(buildCodeDisclosure("Grounding Context (온톨로지 · 인시던트 실측 주입)", pr.grounding_context, "context"));
      }
      if (pr.user_prompt) {
        bodyNodes.push(buildCodeDisclosure("User Prompt (입력 질의)", pr.user_prompt, "user"));
      }
    }

    return bodyNodes;
  }

  function renderTrajectoryStepNode(step) {
    const num = String(step.step ?? "");
    const title = String(step.title || step.phase || "단계");
    const dur = step.duration_ms != null ? `${step.duration_ms}ms` : "";
    return el("div", { className: "traj-step-item", "data-traj-phase": String(step.phase || "") }, [
      el("div", { className: "traj-step-head" }, [
        el("span", { className: "traj-step-left" }, [
          el("span", { className: "traj-step-num" }, num || "•"),
          el("strong", null, title),
        ]),
        dur ? el("span", { className: "cell-mono traj-step-dur" }, dur) : null,
      ]),
      el("div", { className: "traj-step-body" }, buildTrajectoryStepBodyNodes(step, false)),
    ]);
  }

  /* 4b. Typed presentation model shared by the run record and the live reference rail.
     Every label renders a recorded event field. A missing field renders the explicit unknown
     label; nothing is defaulted to zero or inferred. Text is written with textContent only. */
  const UI_TEXT = {
    en: {
      unknown: "Unknown",
      stateDone: "Done",
      stateRunning: "In progress",
      stateFailed: "Failed",
      stateWaiting: "Waiting",
      stateUnknown: "Unknown",
      countItems: "{n}",
      countRows: "{n} rows",
      runRecord: "Run record",
      rrPreparing: "Preparing evidence lookup",
      rrSettled: "{n} steps recorded",
      rrSettledFailed: "{n} steps recorded · {f} failed",
      rrFailed: "Response connection error · {n} steps recorded",
      rrAborted: "Stopped · {n} steps recorded",
      rrProgress: "Step progress",
      rrProgressText: "{done} of {total} steps done",
      rrProgressTextOpen: "{done} steps done · total step count unknown",
      refsCount: "{n} lookups",
      factSteps: "Steps done",
      factDuration: "Recorded duration",
      factReads: "Reference lookups",
      factTokens: "Estimated input tokens",
      factRoute: "Response route",
      share: "{p}% of recorded duration",
      refsLive: "Referencing now",
      refsDone: "Referenced content",
      refsIncomplete: "Referenced content (response incomplete)",
      refsPreparing: "Preparing lookup",
      refsCited: "{n} cited sources",
      refsEmpty: "No reference lookup was recorded for this answer.",
      stage_ontology_resources: "Ontology resources",
      stage_ontology_links: "Ontology links",
      stage_incidents: "Incidents",
      stage_audit_log: "Audit ledger",
      panel_ontology: "Ontology",
      panel_rules: "Rules",
      panel_audit: "Audit ledger",
      panel_incidents: "Incidents",
      panel_live: "Live observation",
      "panel_hil-queue": "Approvals",
      panel_trace: "Trace",
      "panel_blast-radius": "Blast radius",
    },
    ko: {
      unknown: "알 수 없음",
      stateDone: "완료",
      stateRunning: "진행 중",
      stateFailed: "실패",
      stateWaiting: "대기",
      stateUnknown: "알 수 없음",
      countItems: "{n}건",
      countRows: "{n}건",
      runRecord: "실행 기록",
      rrPreparing: "근거 조회 준비 중",
      rrSettled: "{n}단계 기록됨",
      rrSettledFailed: "{n}단계 기록됨 · 실패 {f}",
      rrFailed: "응답 연결 오류 · 기록된 단계 {n}개",
      rrAborted: "중단됨 · 기록된 단계 {n}개",
      rrProgress: "단계 진행",
      rrProgressText: "{total}단계 중 {done}단계 완료",
      rrProgressTextOpen: "{done}단계 완료 · 전체 단계 수 알 수 없음",
      refsCount: "조회 {n}건",
      factSteps: "완료 단계",
      factDuration: "기록된 소요 합계",
      factReads: "참조 조회",
      factTokens: "추정 입력 토큰",
      factRoute: "응답 경로",
      share: "기록된 소요의 {p}%",
      refsLive: "참조 중인 내용",
      refsDone: "참조한 내용",
      refsIncomplete: "참조한 내용 (응답 미완료)",
      refsPreparing: "조회 준비 중",
      refsCited: "인용 출처 {n}건",
      refsEmpty: "이 답변에 기록된 참조 조회가 없습니다.",
      stage_ontology_resources: "온톨로지 리소스",
      stage_ontology_links: "온톨로지 관계",
      stage_incidents: "인시던트",
      stage_audit_log: "감사 원장",
      panel_ontology: "온톨로지",
      panel_rules: "운영 규칙",
      panel_audit: "감사 원장",
      panel_incidents: "인시던트",
      panel_live: "실시간 관측",
      "panel_hil-queue": "승인 요청",
      panel_trace: "추적",
      "panel_blast-radius": "영향 반경",
    },
  };

  /* Judgment-flow, step-record, and evidence-detail labels. Absent data reads as not measured. */
  Object.assign(UI_TEXT.en, {
    notMeasured: "Not measured",
    notRecorded: "Not recorded",
    shareOrder: "{p}% of recorded duration · placed in recorded order (start time not measured)",
    flowLabel: "Judgment flow",
    flowGather: "Evidence",
    flowJudge: "Judgment",
    flowRespond: "Response",
    flowVerify: "Verification",
    flowLookups: "{n} lookups",
    flowChars: "{n} chars",
    flowMeasured: "Evidence measured",
    flowCited: "{n} cited",
    flowInterrupted: "Interrupted",
    flowNoExec: "Read-only · nothing executed",
    flowBlocked: "Change blocked · nothing executed",
    flowExecUnknown: "Execution result not measured",
    flowVerifyHint: "Answer evidence check only. It does not mean an action ran or succeeded.",
    factExecution: "Execution",
    ioSummary: "Step record",
    ioKeys: "Input · References · Model call · Response · Duration · Tokens · Error",
    ioInput: "Input",
    ioRefs: "References",
    ioModel: "Model call",
    ioResponse: "Response",
    ioTime: "Duration",
    ioTokens: "Tokens",
    ioError: "Error",
    ioNoError: "No error recorded",
    ioErrorMissing: "Failed · error detail not recorded",
    ioTokensEst: "~{n} (estimated input)",
    ioTokensInOut: "in {i} · out {o}",
    ioPromptBelow: "User prompt (full text below)",
    ioIntent: "Intent: {v}",
    evDetail: "Evidence detail",
    evKind: "Type",
    evRef: "Reference ID",
    evState: "Measurement",
    evMeasured: "Measured",
    evBody: "Evidence content",
    evBodyMissing: "No evidence body was recorded with this citation. Open the original to read it.",
    evClaims: "Answer claims using this evidence ({n})",
    evNoClaims: "No sentence in the answer cites this evidence.",
    evClaimCount: "{n} claims",
    evF_screen: "Screen",
    evF_resource_id: "Resource",
    evF_rule_id: "Rule",
    evF_policy_id: "Policy",
    evF_observed_at: "Observed at",
    evF_recorded_at: "Recorded at",
    evF_source: "Source",
  });
  Object.assign(UI_TEXT.ko, {
    notMeasured: "미측정",
    notRecorded: "미기록",
    shareOrder: "기록된 소요의 {p}% · 기록 순서 기준 배치(시작 시각 미측정)",
    flowLabel: "판단 흐름",
    flowGather: "근거 수집",
    flowJudge: "판단",
    flowRespond: "응답",
    flowVerify: "검증",
    flowLookups: "조회 {n}건",
    flowChars: "{n}자",
    flowMeasured: "근거 실측",
    flowCited: "인용 {n}건",
    flowInterrupted: "중단됨",
    flowNoExec: "조회 전용 · 실행 없음",
    flowBlocked: "변경 차단 · 실행 없음",
    flowExecUnknown: "실행 결과 미측정",
    flowVerifyHint: "답변 근거 검증 상태입니다. 실제 실행 성공을 뜻하지 않습니다.",
    factExecution: "실행",
    ioSummary: "단계 기록",
    ioKeys: "입력 · 참조 · 모델 호출 · 응답 · 시간 · 토큰 · 오류",
    ioInput: "입력",
    ioRefs: "참조",
    ioModel: "모델 호출",
    ioResponse: "응답",
    ioTime: "시간",
    ioTokens: "토큰",
    ioError: "오류",
    ioNoError: "기록된 오류 없음",
    ioErrorMissing: "실패 · 오류 내용 미기록",
    ioTokensEst: "추정 입력 ~{n}",
    ioTokensInOut: "입력 {i} · 출력 {o}",
    ioPromptBelow: "User Prompt (아래 전문)",
    ioIntent: "의도: {v}",
    evDetail: "근거 상세",
    evKind: "근거 종류",
    evRef: "참조 ID",
    evState: "측정 상태",
    evMeasured: "실측",
    evBody: "근거 내용",
    evBodyMissing: "이 인용에는 근거 본문이 기록되지 않았습니다. 원본 보기에서 확인하세요.",
    evClaims: "이 근거를 쓴 답변 주장 ({n})",
    evNoClaims: "답변 본문에 이 근거를 인용한 문장이 없습니다.",
    evClaimCount: "주장 {n}",
    evF_screen: "화면",
    evF_resource_id: "리소스",
    evF_rule_id: "규칙",
    evF_policy_id: "정책",
    evF_observed_at: "관측 시각",
    evF_recorded_at: "기록 시각",
    evF_source: "출처",
  });

  function uiLocale() {
    return String(document.documentElement.lang || "").toLowerCase().startsWith("en") ? "en" : "ko";
  }

  function hasText(key) {
    return Object.prototype.hasOwnProperty.call(UI_TEXT.en, key);
  }

  function tx(key, vars) {
    const table = UI_TEXT[uiLocale()] || UI_TEXT.en;
    let out = Object.prototype.hasOwnProperty.call(table, key) ? table[key] : hasText(key) ? UI_TEXT.en[key] : String(key);
    if (vars && typeof vars === "object") {
      Object.keys(vars).forEach((name) => {
        out = out.split(`{${name}}`).join(String(vars[name]));
      });
    }
    return out;
  }

  const STATUS_ALIASES = {
    done: ["done", "complete", "completed", "ok", "success", "succeeded"],
    running: ["running", "active", "in_progress", "in-progress", "streaming", "started"],
    failed: ["failed", "failure", "error", "errored", "timeout", "timed_out"],
    waiting: ["pending", "queued", "waiting"],
  };
  const STATE_LABEL_KEYS = {
    done: "stateDone",
    running: "stateRunning",
    failed: "stateFailed",
    waiting: "stateWaiting",
    unknown: "stateUnknown",
  };

  /* Closed state model for a recorded step: done | running | failed | waiting | unknown.
     Exact machine values only; an absent or unrecognized status is unknown, never done. */
  function normalizeStatus(raw) {
    const value = raw == null ? "" : String(raw).trim().toLowerCase();
    if (!value) return "unknown";
    const found = Object.keys(STATUS_ALIASES).find((state) => STATUS_ALIASES[state].includes(value));
    return found || "unknown";
  }

  function stateLabel(state, raw) {
    const label = tx(STATE_LABEL_KEYS[state] || "stateUnknown");
    const rawText = raw == null ? "" : String(raw).trim();
    return state === "unknown" && rawText ? `${label} · ${rawText}` : label;
  }

  function finiteOrNull(value) {
    if (typeof value === "number") return Number.isFinite(value) ? value : null;
    if (typeof value === "string" && value.trim() !== "" && Number.isFinite(Number(value))) return Number(value);
    return null;
  }

  function textOrUnknown(value) {
    const text = value == null ? "" : String(value).trim();
    return text || tx("unknown");
  }

  function formatDurationMs(value) {
    const n = finiteOrNull(value);
    if (n === null || n < 0) return tx("unknown");
    return n >= 1000 ? `${(n / 1000).toFixed(2)}s` : `${Math.round(n)}ms`;
  }

  function formatCount(value) {
    const n = finiteOrNull(value);
    return n === null || n < 0 ? tx("unknown") : tx("countRows", { n });
  }

  function catalogLabel(prefix, raw) {
    const value = raw == null ? "" : String(raw).trim();
    if (!value) return tx("unknown");
    const key = `${prefix}_${value}`;
    return hasText(key) ? tx(key) : value;
  }

  function readTracePrefs() {
    let prefs = {};
    try {
      prefs = (window.fdaiV4Prefs && typeof window.fdaiV4Prefs.get === "function" && window.fdaiV4Prefs.get()) || {};
    } catch (_e) {
      prefs = {};
    }
    // Same default rule as the Settings switches: an explicit browser preference wins, otherwise on.
    return {
      runRecord: prefs.captureModelTrace !== false,
      collapsed: prefs.collapseChatTrace !== false,
      showTokens: prefs.showTokenUsage !== false,
    };
  }

  const SVG_NS = "http://www.w3.org/2000/svg";
  function svgNode(tag, className, attrs) {
    const node = document.createElementNS(SVG_NS, tag);
    if (className) node.setAttribute("class", className);
    Object.keys(attrs || {}).forEach((name) => node.setAttribute(name, String(attrs[name])));
    return node;
  }

  /* One decorative glyph for every state; CSS morphs ring -> arc -> check/cross by data-state. */
  function createStateGlyph(state) {
    const svg = svgNode("svg", "", { viewBox: "0 0 16 16", width: 16, height: 16, focusable: "false" });
    svg.append(
      svgNode("circle", "fx-glyph-ring", { cx: 8, cy: 8, r: 6.25 }),
      svgNode("circle", "fx-glyph-arc", { cx: 8, cy: 8, r: 6.25 }),
      svgNode("path", "fx-glyph-check", { d: "M5 8.3l2.1 2.1L11.2 6" }),
      svgNode("path", "fx-glyph-cross", { d: "M5.6 5.6l4.8 4.8M10.4 5.6l-4.8 4.8" }),
      svgNode("circle", "fx-glyph-dot", { cx: 8, cy: 8, r: 1.6 })
    );
    return el("span", { className: "fx-glyph", "data-state": state || "unknown", "aria-hidden": "true" }, svg);
  }

  function stepSignature(value) {
    try {
      return JSON.stringify(value);
    } catch (_e) {
      return String(Math.random());
    }
  }

  /* Motion stops while the tab is hidden; CSS pauses every chat animation on this attribute. */
  const syncMotionPause = () => {
    document.documentElement.toggleAttribute("data-fx-paused", document.hidden === true);
  };
  document.addEventListener("visibilitychange", syncMotionPause);
  syncMotionPause();

  /* Only plain public text is rendered; objects and unknown shapes are never stringified. */
  function publicText(value) {
    if (typeof value === "string") return value.trim();
    if (typeof value === "number" && Number.isFinite(value)) return String(value);
    return "";
  }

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
    node.classList.remove("fx-context-flash");
    void node.offsetWidth;
    node.classList.add("fx-context-flash");
    const clear = (ev) => {
      if (ev.target !== node) return;
      node.classList.remove("fx-context-flash");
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

  /* Run-record step fields. Every row is a recorded public value or the explicit not-measured label. */
  function buildStepIoNode(step, state) {
    const nm = tx("notMeasured");
    const pr = step.prompt && typeof step.prompt === "object" ? step.prompt : null;
    const d = step.details && typeof step.details === "object" ? step.details : null;
    const usage = step.usage && typeof step.usage === "object" ? step.usage : {};
    const rows = [];
    const add = (id, label, value) => {
      rows.push(
        el("div", { className: "traj-rr-io-row", "data-io": id, "data-measured": value ? "true" : "false" }, [
          el("dt", null, label),
          el("dd", null, value || nm),
        ])
      );
    };
    add(
      "input",
      tx("ioInput"),
      publicText(step.input) ||
        (d && publicText(d.intent) ? tx("ioIntent", { v: publicText(d.intent) }) : "") ||
        (pr && publicText(pr.user_prompt) ? tx("ioPromptBelow") : "")
    );
    add("refs", tx("ioRefs"), Array.isArray(step.queries) ? tx("flowLookups", { n: step.queries.length }) : "");
    add(
      "model",
      tx("ioModel"),
      publicText(step.model) || publicText(step.model_route) || (pr ? publicText(pr.model_route) : "")
    );
    add("response", tx("ioResponse"), publicText(step.response) || publicText(step.output) || publicText(step.result));
    const ms = finiteOrNull(step.duration_ms);
    add("time", tx("ioTime"), ms !== null && ms >= 0 ? formatDurationMs(ms) : "");
    if (readTracePrefs().showTokens) {
      const tin = finiteOrNull(usage.input_tokens != null ? usage.input_tokens : step.input_tokens);
      const tout = finiteOrNull(usage.output_tokens != null ? usage.output_tokens : step.output_tokens);
      const total = finiteOrNull(step.tokens != null ? step.tokens : usage.total_tokens);
      const est = pr ? finiteOrNull(pr.estimated_tokens) : null;
      let tokens = "";
      if (tin !== null || tout !== null) {
        tokens = tx("ioTokensInOut", { i: tin === null ? nm : tin, o: tout === null ? nm : tout });
      } else if (total !== null) tokens = String(total);
      else if (est !== null) tokens = tx("ioTokensEst", { n: est });
      add("tokens", tx("ioTokens"), tokens);
    }
    const errorText = publicText(step.error) || publicText(step.error_message);
    if (errorText) add("error", tx("ioError"), errorText);
    else if (state === "failed") add("error", tx("ioError"), tx("ioErrorMissing"));
    else if (state === "done") add("error", tx("ioError"), tx("ioNoError"));
    else add("error", tx("ioError"), "");
    return el("details", { className: "traj-rr-io", open: state === "failed" }, [
      el("summary", null, [
        el("span", { className: "traj-sub-label" }, tx("ioSummary")),
        el("span", { className: "traj-rr-io-keys" }, tx("ioKeys")),
      ]),
      el("dl", null, rows),
    ]);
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
    const root = el("ol", { className: "chat-flow", "data-chat-flow": "", "aria-label": tx("flowLabel") });
    const targetOf = (id) => {
      const node = typeof targets[id] === "function" ? targets[id]() : null;
      return node && !node.hidden ? node : null;
    };
    ids.forEach((id, idx) => {
      const glyph = createStateGlyph("waiting");
      const valueEl = el("span", { className: "chat-flow-value" });
      const noteEl = el("span", { className: "chat-flow-note", hidden: true });
      const stateEl = el("span", { className: "fx-sr-only" });
      const btn = el("button", { type: "button", className: "chat-flow-btn" }, [
        glyph,
        el("span", { className: "chat-flow-text" }, [
          el("span", { className: "chat-flow-name" }, tx(names[id])),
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
        { className: `chat-flow-stage${live && !preferReducedMotion() ? " is-entering" : ""}`, "data-flow-stage": id },
        btn
      );
      if (live) li.style.setProperty("--fx-i", String(idx));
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
          const route = s.prompt ? publicText(s.prompt.model_route) : "";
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
          rec.valueEl.classList.remove("traj-rr-swap");
          if (!first && rec.valueEl.isConnected && !preferReducedMotion() && !document.hidden) {
            void rec.valueEl.offsetWidth;
            rec.valueEl.classList.add("traj-rr-swap");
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

  /* 4b. Claim <-> evidence linker. A citation chip selects its source row and opens the exact
     recorded evidence detail; the detail lists every answer block that cites it. */
  const CITE_BODY_KEYS = ["excerpt", "snippet", "quote", "content", "summary", "detail"];
  const CITE_FACT_KEYS = ["screen", "resource_id", "rule_id", "policy_id", "observed_at", "recorded_at", "source"];
  const CLAIM_SELECTOR = "p, li, td, th, blockquote, h1, h2, h3, h4, h5, h6";

  function createEvidenceLinker(proseWrap, evidenceWrap) {
    let citations = [];
    let measurement = "";
    let selected = "";

    const claimBlocks = (num) => {
      const out = [];
      proseWrap.querySelectorAll("[data-cite-ref]").forEach((chip) => {
        if (chip.getAttribute("data-cite-ref") !== num) return;
        const block = chip.closest(CLAIM_SELECTOR) || chip.parentElement;
        if (block && !out.includes(block)) out.push(block);
      });
      return out;
    };
    const rows = () => Array.from(evidenceWrap.querySelectorAll("[data-cite-item]"));

    const buildDetail = (num) => {
      const c = citations.find((x) => x && String(x.id != null ? x.id : "") === num) || {};
      const facts = [
        [tx("evKind"), catalogLabel("panel", c.panel_id)],
        [tx("evRef"), textOrUnknown(c.ref_id)],
        [tx("evState"), measurement === "measured" ? tx("evMeasured") : tx("notMeasured")],
      ];
      CITE_FACT_KEYS.forEach((key) => {
        const value = publicText(c[key]);
        if (value) facts.push([tx(`evF_${key}`), value]);
      });
      const bodies = [];
      CITE_BODY_KEYS.forEach((key) => {
        const value = publicText(c[key]);
        if (value && !bodies.includes(value)) bodies.push(value);
      });
      const blocks = claimBlocks(num);
      const children = [
        el(
          "dl",
          { className: "source-detail-facts" },
          facts.map(([k, v]) => el("div", null, [el("dt", null, k), el("dd", null, v)]))
        ),
        el("div", { className: "source-detail-label" }, tx("evBody")),
      ];
      if (bodies.length) bodies.forEach((b) => children.push(el("p", { className: "source-detail-body" }, b)));
      else children.push(el("p", { className: "source-detail-empty" }, tx("evBodyMissing")));
      children.push(el("div", { className: "source-detail-label" }, tx("evClaims", { n: blocks.length })));
      if (blocks.length) {
        children.push(
          el(
            "ol",
            { className: "source-claims" },
            blocks.map((block) => {
              const btn = el(
                "button",
                { type: "button", className: "source-claim" },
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
      } else children.push(el("p", { className: "source-detail-empty" }, tx("evNoClaims")));
      return el("div", { className: "source-detail-inner" }, children);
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
        row.classList.toggle("is-highlighted", on);
        const toggle = row.querySelector("[data-cite-toggle]");
        if (toggle) toggle.setAttribute("aria-expanded", on ? "true" : "false");
        const countEl = row.querySelector("[data-cite-claims]");
        if (countEl) countEl.textContent = tx("evClaimCount", { n: claimBlocks(num).length });
        let detail = row.querySelector(".source-detail");
        if (on) {
          if (!detail) {
            detail = el("div", { className: "source-detail" });
            row.appendChild(detail);
          }
          detail.replaceChildren(buildDetail(num));
          void detail.offsetHeight;
          detail.classList.add("is-open");
        } else if (detail) detail.classList.remove("is-open");
      });
    };

    const select = (num, origin) => {
      const next = String(num == null ? "" : num);
      selected = origin === "row" && selected === next ? "" : next;
      const box = evidenceWrap.querySelector("[data-citations-box]");
      if (box && selected) box.open = true;
      apply();
      if (!selected) return;
      const row = rows().find((r) => r.getAttribute("data-cite-item") === selected) || null;
      if (origin === "row") {
        claimBlocks(selected).forEach(flashContext);
      } else if (row && !evidenceWrap.hidden) {
        revealNode(row);
        flashContext(row);
      }
    };

    evidenceWrap.addEventListener("click", (ev) => {
      const toggle = ev.target && ev.target.closest ? ev.target.closest("[data-cite-toggle]") : null;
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
        if (selected && !citations.some((x) => x && String(x.id != null ? x.id : "") === selected)) selected = "";
        apply();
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

  /* Trajectory widget. Legacy mode keeps the one-line accordion unchanged. Run-record mode
     (Settings > AI model call trace on) renders the same recorded steps as a staged timeline. */
  function createTrajectoryWidget() {
    const stepsMap = new Map();
    const stepNodes = new Map();
    const detailsEl = el("details", { className: "chat-trajectory", open: false });
    let settled = "";
    let mode = "";
    let view = null;
    let enterAt = 0;
    let enterIndex = 0;
    Shimmer.markStreaming(detailsEl, true);

    const orderedEntries = () =>
      Array.from(stepsMap.entries()).sort((a, b) => (a[1].step || 0) - (b[1].step || 0));
    const orderedSteps = () => orderedEntries().map((entry) => entry[1]);

    const buildLegacyView = () => {
      const statusDot = el("span", { className: "cs-dot" });
      const titleEl = el("span", { className: "traj-summary-title" }, "추론 · 온톨로지 조회 준비 중…");
      const metaEl = el("span", { className: "traj-summary-meta cell-mono" }, "0/5");
      const listEl = el("div", { className: "traj-steps-list" });
      detailsEl.removeAttribute("data-traj-state");
      detailsEl.replaceChildren(
        el("summary", { className: "chat-trajectory-head" }, [
          el("span", { className: "traj-summary-left" }, [statusDot, titleEl]),
          metaEl,
        ]),
        listEl
      );
      return {
        render() {
          const steps = orderedSteps();
          listEl.replaceChildren(...steps.map(renderTrajectoryStepNode));
          if (!steps.length && !settled) return;
          const totalMs = steps.reduce((acc, s) => acc + Number(s.duration_ms || 0), 0);
          const queryCount = steps.reduce((acc, s) => acc + (Array.isArray(s.queries) ? s.queries.length : 0), 0);
          if (settled) {
            detailsEl.classList.add("is-complete");
            Shimmer.markStreaming(detailsEl, false);
            titleEl.textContent = `추론 완료 · ${steps.length}단계 · SQL ${queryCount}건 · 프롬프트`;
            metaEl.textContent = `${totalMs}ms ⌄`;
          } else {
            const latest = steps[steps.length - 1];
            titleEl.textContent = latest ? `${latest.title}…` : "온톨로지 · 근거 조회 중…";
            metaEl.textContent = `${steps.length}/5 · ${totalMs}ms`;
          }
        },
      };
    };

    const buildRecordView = () => {
      const glyph = createStateGlyph("running");
      const titleEl = el("span", { className: "traj-summary-title" });
      const metaEl = el("span", { className: "traj-summary-meta cell-mono" });
      const progressEl = el("div", {
        className: "traj-rr-progress",
        role: "progressbar",
        "aria-valuemin": "0",
      });
      const factsEl = el("dl", { className: "traj-rr-facts" });
      const listEl = el("ol", { className: "traj-rr-steps" });
      stepNodes.clear();
      detailsEl.replaceChildren(
        el("summary", { className: "chat-trajectory-head traj-rr-head" }, [
          glyph,
          el("span", { className: "traj-rr-headline" }, [
            el("span", { className: "traj-rr-eyebrow" }, tx("runRecord")),
            titleEl,
          ]),
          metaEl,
          el("span", { className: "traj-rr-chevron", "aria-hidden": "true" }),
          progressEl,
        ]),
        el("div", { className: "traj-rr-body" }, [factsEl, listEl])
      );

      const measure = () => {
        const steps = orderedSteps();
        const out = { steps, total: null, knownMs: 0, hasMs: false, reads: 0, done: 0, failed: 0, prompt: null };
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
        });
        return out;
      };

      const renderStep = (step, animate) => {
        const state = normalizeStatus(step.status);
        const stepNo = finiteOrNull(step.step);
        const barFill = el("span", { className: "traj-rr-bar-fill" });
        const barEl = el("div", { className: "traj-rr-bar", "aria-hidden": "true" }, barFill);
        const durEl = el("span", { className: "cell-mono traj-step-dur" }, formatDurationMs(step.duration_ms));
        const node = el(
          "li",
          {
            className: `traj-rr-step${animate ? " is-entering" : ""}`,
            "data-state": state,
            "data-traj-phase": String(step.phase || ""),
          },
          [
            el("span", { className: "traj-rr-node" }, createStateGlyph(state)),
            el("div", { className: "traj-rr-main" }, [
              el("div", { className: "traj-rr-step-head" }, [
                el("span", { className: "traj-rr-step-num cell-mono" }, stepNo === null ? "–" : String(stepNo).padStart(2, "0")),
                el("strong", { className: "traj-rr-step-title" }, textOrUnknown(step.title || step.phase)),
                el("span", { className: "traj-rr-state", "data-state": state }, stateLabel(state, step.status)),
                durEl,
              ]),
              barEl,
              buildStepIoNode(step, state),
              el("div", { className: "traj-step-body" }, buildTrajectoryStepBodyNodes(step, true)),
            ]),
          ]
        );
        if (animate) {
          const now = window.performance && typeof window.performance.now === "function" ? window.performance.now() : Date.now();
          if (now - enterAt > 600) enterIndex = 0;
          enterAt = now;
          node.style.setProperty("--fx-i", String(enterIndex));
          enterIndex += 1;
        }
        return { node, barEl, barFill, durEl };
      };

      const applyShares = (m) => {
        let offset = 0;
        orderedEntries().forEach(([key, step]) => {
          const rec = stepNodes.get(key);
          if (!rec) return;
          const ms = finiteOrNull(step.duration_ms);
          if (ms === null || ms < 0 || !m.hasMs || m.knownMs <= 0) {
            rec.barEl.setAttribute("data-share", "unknown");
            rec.barFill.style.marginLeft = "0%";
            rec.barFill.style.width = "0%";
            rec.durEl.removeAttribute("title");
            return;
          }
          const pct = Math.round((ms / m.knownMs) * 100);
          const start = Math.min(98, Math.round((offset / m.knownMs) * 100));
          offset += ms;
          rec.barEl.setAttribute("data-share", String(pct));
          rec.barFill.style.marginLeft = `${start}%`;
          rec.barFill.style.width = `${Math.min(100 - start, Math.max(2, pct))}%`;
          rec.durEl.setAttribute("title", tx("shareOrder", { p: pct }));
        });
      };

      return {
        render(animateNew) {
          const entries = orderedEntries();
          const liveKeys = new Set();
          entries.forEach(([key, step], idx) => {
            liveKeys.add(key);
            const sig = `${stepSignature(step)}|${readTracePrefs().showTokens ? 1 : 0}`;
            const prev = stepNodes.get(key);
            if (prev && prev.sig === sig) return;
            const rec = renderStep(step, Boolean(animateNew) && !prev && !preferReducedMotion());
            rec.sig = sig;
            if (prev) {
              carryOpenState(prev.node, rec.node);
              prev.node.replaceWith(rec.node);
            }
            else listEl.insertBefore(rec.node, listEl.children[idx] || null);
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
            title = latest ? textOrUnknown(latest.title || latest.phase) : tx("rrPreparing");
          }
          detailsEl.setAttribute("data-traj-state", state);
          detailsEl.classList.toggle("is-complete", settled === "complete");
          Shimmer.markStreaming(detailsEl, !settled);
          glyph.setAttribute("data-state", state);
          if (titleEl.textContent !== title) {
            titleEl.textContent = title;
            titleEl.classList.remove("traj-rr-swap");
            if (titleEl.isConnected && !preferReducedMotion()) {
              void titleEl.offsetWidth;
              titleEl.classList.add("traj-rr-swap");
            }
          }

          const totalLabel = m.total === null ? tx("unknown") : String(m.total);
          const durationLabel = m.hasMs ? formatDurationMs(m.knownMs) : tx("unknown");
          metaEl.textContent = `${m.done}/${totalLabel} · ${durationLabel}`;

          const segCount = Math.max(m.total === null ? count : m.total, count);
          if (progressEl.childElementCount !== segCount) {
            progressEl.replaceChildren(
              ...Array.from({ length: segCount }, () => el("span", { className: "traj-rr-seg" }))
            );
          }
          Array.from(progressEl.children).forEach((seg, idx) => {
            seg.setAttribute("data-state", idx < count ? normalizeStatus(m.steps[idx].status) : "pending");
          });
          progressEl.setAttribute("aria-label", tx("rrProgress"));
          progressEl.setAttribute("aria-valuemax", String(segCount));
          progressEl.setAttribute("aria-valuenow", String(m.done));
          progressEl.setAttribute(
            "aria-valuetext",
            m.total === null
              ? tx("rrProgressTextOpen", { done: m.done })
              : tx("rrProgressText", { done: m.done, total: totalLabel })
          );
          progressEl.hidden = segCount === 0;

          const facts = [
            [tx("factSteps"), `${m.done}/${totalLabel}`],
            [tx("factDuration"), durationLabel],
            [tx("factReads"), tx("countItems", { n: m.reads })],
          ];
          if (readTracePrefs().showTokens) {
            const tokens = m.prompt ? finiteOrNull(m.prompt.estimated_tokens) : null;
            facts.push([tx("factTokens"), tokens === null ? tx("unknown") : `~${tokens}`]);
          }
          facts.push([tx("factRoute"), textOrUnknown(m.prompt ? m.prompt.model_route : "")]);
          const guardStep = m.steps.find((s) => s.details && typeof s.details === "object" && s.details.policy_guard);
          facts.push([tx("factExecution"), guardLabel(guardStep ? guardStep.details.policy_guard : "")]);
          factsEl.replaceChildren(
            ...facts.map(([label, value]) =>
              el("div", { className: "traj-rr-fact" }, [el("dt", null, label), el("dd", null, value)])
            )
          );

          if (detailsEl.isConnected && !preferReducedMotion()) {
            window.requestAnimationFrame(() => applyShares(m));
          } else {
            applyShares(m);
          }
        },
      };
    };

    const applyMode = () => {
      const prefs = readTracePrefs();
      const next = prefs.runRecord ? "record" : "legacy";
      if (next !== mode) {
        mode = next;
        detailsEl.classList.toggle("traj-rr", mode === "record");
        detailsEl.setAttribute("data-traj-mode", mode);
        view = mode === "record" ? buildRecordView() : buildLegacyView();
        detailsEl.open = mode === "record" ? !prefs.collapsed : false;
      }
      view.render(false);
    };
    applyMode();

    const widget = {
      el: detailsEl,
      upsertStep(step) {
        if (!step || typeof step !== "object") return;
        const key = String(step.phase || step.step || stepsMap.size);
        stepsMap.set(key, step);
        view.render(true);
        if (mode === "legacy") Shimmer.bg(detailsEl);
      },
      setAll(steps, completed) {
        if (!Array.isArray(steps) || !steps.length) return;
        stepsMap.clear();
        steps.forEach((s, idx) => {
          stepsMap.set(String(s.phase || s.step || idx), s);
        });
        if (completed) settled = "complete";
        view.render(detailsEl.isConnected);
      },
      complete() {
        settled = "complete";
        view.render(false);
      },
      /* Terminal state for an interrupted turn. Legacy mode keeps its previous completed header. */
      settle(state) {
        settled = state === "failed" || state === "aborted" ? state : "complete";
        view.render(false);
      },
      getSteps() {
        return orderedSteps();
      },
      syncMode: applyMode,
    };
    detailsEl.__fdaiTrajectory = widget;
    if (typeof window.WeakRef === "function") trajectoryWidgetRefs.add(new window.WeakRef(detailsEl));
    return widget;
  }

  /* 4c. Live reference rail: what the answer is reading, as each recorded lookup arrives.
     Items come from the `queries` of trajectory events; a lookup has no status of its own, so it
     shows the recorded status of the step that ran it. */
  function createReferenceRail(options) {
    const live = Boolean(options && options.live);
    const items = new Map();
    let state = live ? "streaming" : "complete";
    let activity = "";
    let citedCount = null;
    let enterAt = 0;
    let enterIndex = 0;

    const glyph = createStateGlyph(live ? "running" : "done");
    const titleEl = el("span", { className: "chat-refs-title" });
    const activityEl = el("span", { className: "chat-refs-activity" });
    const countEl = el("span", { className: "chat-refs-count cell-mono" });
    const listEl = el("ul", { className: "chat-refs-list" });
    const emptyEl = el("p", { className: "chat-refs-empty", hidden: true });
    const root = el("details", { className: "chat-refs", "data-chat-refs": "", open: live }, [
      el("summary", { className: "chat-refs-head" }, [
        glyph,
        titleEl,
        activityEl,
        countEl,
        el("span", { className: "traj-rr-chevron", "aria-hidden": "true" }),
      ]),
      listEl,
      emptyEl,
    ]);

    const GLYPH_BY_STATE = { streaming: "running", complete: "done", failed: "failed", aborted: "unknown" };
    const refresh = () => {
      const count = items.size;
      root.setAttribute("data-state", state);
      glyph.setAttribute("data-state", GLYPH_BY_STATE[state] || "unknown");
      titleEl.textContent =
        state === "streaming" ? tx("refsLive") : state === "complete" ? tx("refsDone") : tx("refsIncomplete");
      activityEl.hidden = state !== "streaming";
      activityEl.textContent = state === "streaming" ? activity || tx("refsPreparing") : "";
      const parts = [tx("refsCount", { n: count })];
      if (citedCount !== null) parts.push(tx("refsCited", { n: citedCount }));
      countEl.textContent = parts.join(" · ");
      emptyEl.textContent = tx("refsEmpty");
      emptyEl.hidden = !(count === 0 && state !== "streaming");
      root.hidden = !live && count === 0;
    };

    let activityFromStepEvent = false;
    const ingestStep = (step) => {
      if (!step || typeof step !== "object") return;
      // Until a `step` event supplies its own label, show the recorded title of the latest step.
      const stepTitle = step.title == null ? "" : String(step.title).trim();
      if (stepTitle && !activityFromStepEvent) activity = stepTitle;
      if (!Array.isArray(step.queries)) {
        refresh();
        return;
      }
      const stepState = normalizeStatus(step.status);
      step.queries.forEach((q, idx) => {
        if (!q || typeof q !== "object") return;
        const key = `${String(step.phase || step.step || "")}#${idx}`;
        const sig = stepSignature([q.stage, q.title, q.row_count, q.duration_ms, q.summary, stepState]);
        const prev = items.get(key);
        if (prev && prev.sig === sig) return;
        const animate = live && state === "streaming" && !prev && !preferReducedMotion();
        const summary = q.summary == null ? "" : String(q.summary).trim();
        const node = el(
          "li",
          { className: `chat-ref${animate ? " is-entering" : ""}`, "data-ref-state": stepState },
          [
            createStateGlyph(stepState),
            el("span", { className: "chat-ref-main" }, [
              el("span", { className: "chat-ref-kind" }, catalogLabel("stage", q.stage)),
              el("span", { className: "chat-ref-title" }, textOrUnknown(q.title)),
              summary ? el("span", { className: "chat-ref-summary" }, summary) : null,
            ]),
            el(
              "span",
              { className: "chat-ref-meta cell-mono" },
              `${formatCount(q.row_count)} · ${formatDurationMs(q.duration_ms)}`
            ),
            el("span", { className: "fx-sr-only" }, stateLabel(stepState, step.status)),
          ]
        );
        if (animate) {
          const now = window.performance && typeof window.performance.now === "function" ? window.performance.now() : Date.now();
          if (now - enterAt > 600) enterIndex = 0;
          enterAt = now;
          node.style.setProperty("--fx-i", String(enterIndex));
          enterIndex += 1;
        }
        if (prev) prev.node.replaceWith(node);
        else listEl.appendChild(node);
        items.set(key, { node, sig });
      });
      refresh();
    };

    refresh();
    return {
      el: root,
      ingestStep,
      ingestAll(steps) {
        if (Array.isArray(steps)) steps.forEach(ingestStep);
      },
      /* Latest recorded `step` event label, shown only while the turn is streaming. */
      setActivity(label) {
        const next = label == null ? "" : String(label).trim();
        if (!next) return;
        activity = next;
        activityFromStepEvent = true;
        refresh();
      },
      setCitations(count) {
        citedCount = finiteOrNull(count);
        refresh();
      },
      settle(next) {
        state = next === "failed" || next === "aborted" ? next : "complete";
        refresh();
      },
      getCount() {
        return items.size;
      },
    };
  }


  /* 5. Evidence Block Builder (Discussion + Proposal + Citations + Followups) */
  function buildEvidenceFragment(payload, opts) {
    const o = opts || {};
    const frag = document.createDocumentFragment();
    if (!payload || typeof payload !== "object") return frag;

    if (Array.isArray(payload.agent_discussion) && payload.agent_discussion.length) {
      const grid = el("div", { className: "sse-discussion-grid", "aria-label": "멀티 에이전트 협력 검토" });
      payload.agent_discussion.forEach((d) => {
        grid.appendChild(
          el("div", { className: "sse-discussion-item" }, [
            el("div", { className: "sse-discussion-head" }, [
              el("span", { className: "sse-discussion-agent" }, [
                el("img", { src: safeAssetSrc(d.icon, "/agent-icons/bragi.svg"), alt: "" }),
                String(d.agent || ""),
              ]),
              makeBadge("tone-neutral", String(d.role || ""), false),
            ]),
            el("div", null, String(d.stance || "")),
          ])
        );
      });
      frag.appendChild(grid);
    }

    if (payload.proposal_draft && typeof payload.proposal_draft === "object") {
      const pr = payload.proposal_draft;
      const hilHref = pr.panel_id
        ? buildDeepLink(pr.panel_id, pr.item_id || pr.id)
        : safeInternalHref(pr.href, buildDeepLink("hil-queue", pr.item_id || pr.id));
      const ontHref = buildDeepLink("ontology", pr.target_id || o.selectedNode || "");
      const sgs = Array.isArray(pr.safeguards) ? pr.safeguards : [];
      const shortFn = window.fdaiV4Humanize && window.fdaiV4Humanize.shortResourceId;
      const cleanTitle = shortFn ? shortFn(pr.title || "조회 전용 검토 초안") : String(pr.title || "조회 전용 검토 초안");
      const sgDetails = sgs.length
        ? el("details", { className: "chat-proposal-sg-details" }, [
            el("summary", null, [
              el("span", null, `안전장치 ${sgs.length} / ${sgs.length} 항목 확인`),
              el("span", { style: "font-size:11px;opacity:0.75" }, "펼치기 ⌄"),
            ]),
            el(
              "div",
              { className: "chat-safeguards-row" },
              sgs.map((sg) => el("span", { className: "safeguard-pill" }, `✓ ${sg}`))
            ),
          ])
        : null;
      frag.appendChild(
        el("div", { className: "chat-proposal-compact" }, [
          el("div", { className: "chat-proposal-compact-head" }, [
            el("span", { className: "chat-proposal-compact-title", title: String(pr.title || "") }, cleanTitle),
            makeBadge("tone-human", `조회 전용 · ${pr.risk_class || "A3"}`, true),
          ]),
          pr.read_only_notice
            ? el("div", { style: "font-size:12px;color:var(--cs-text-soft);line-height:1.45" }, String(pr.read_only_notice))
            : null,
          sgDetails,
          el("div", { className: "chat-proposal-compact-foot" }, [
            el("span", { style: "font-size:11.5px;color:var(--cs-text-soft)" }, pr.id ? `검토 번호 ${shortFn ? shortFn(pr.id) : pr.id}` : "승인 워크플로 연계"),
            el("div", { className: "toolbar-inline" }, [
              el("a", { className: "cs-btn cs-btn-sm cs-btn-accent", href: hilHref }, "승인 검토 →"),
              el("a", { className: "cs-btn cs-btn-sm", href: ontHref }, "계통 →"),
            ]),
          ]),
        ])
      );
    }

    if (Array.isArray(payload.citations) && payload.citations.length) {
      const listEl = el("ul", { className: "source-list" });
      payload.citations.forEach((c, idx) => {
        const href = c.panel_id
          ? buildDeepLink(c.panel_id, c.item_id)
          : safeInternalHref(c.href, buildDeepLink("audit", c.item_id));
        const item = el("li", { className: "source-list-item source-card", "data-cite-item": String(c.id ?? "") }, [
          el("span", { className: "source-card-main" }, [
            el("span", { className: "source-card-label" }, [
              el("strong", null, `[${c.id ?? ""}]`),
              ` ${textOrUnknown(c.label)}`,
            ]),
            el("span", { className: "source-card-ref" }, [
              el("span", { className: "source-card-kind" }, catalogLabel("panel", c.panel_id)),
              el("code", { className: "source-card-id" }, textOrUnknown(c.ref_id)),
            ]),
          ]),
          el("button", { type: "button", className: "source-card-toggle", "data-cite-toggle": "", "aria-expanded": "false" }, [
            tx("evDetail"),
            el("span", { className: "source-card-claims cell-mono", "data-cite-claims": "" }),
          ]),
          el("a", { className: "insp-mini-link", href }, "원본 보기 →"),
          el("div", { className: "source-detail" }),
        ]);
        item.style.setProperty("--fx-i", String(idx));
        listEl.appendChild(item);
      });
      frag.appendChild(
        el(
          "details",
          {
            className: "cs-disclosure chat-sources",
            "data-citations-box": "1",
            style: "width:100%",
            open: Boolean(o.openSources),
          },
          [
            el("summary", null, [
              el("span", null, `근거 출처 (${payload.citations.length}건) · 조회 전용`),
              el("span", { className: "disc-meta" }, payload.measurement_state === "measured" ? "실측 검증됨" : "미측정"),
            ]),
            el("div", { className: "disc-body" }, listEl),
          ]
        )
      );
    }

    if (Array.isArray(payload.followups) && payload.followups.length) {
      const fw = el("div", { className: "chat-followups" });
      payload.followups.forEach((q) => {
        const txt = String(q || "").trim();
        if (!txt) return;
        const chip = el("button", { type: "button", className: "signal-chip", "data-quick-ask": txt }, txt);
        if (typeof o.onQuickAsk === "function") {
          chip.addEventListener("click", (ev) => {
            ev.preventDefault();
            ev.stopImmediatePropagation();
            o.onQuickAsk(txt);
          });
        }
        fw.appendChild(chip);
      });
      frag.appendChild(fw);
    }

    return frag;
  }

  function buildTurnActionBar(opts) {
    const o = opts || {};
    const copyBtn = el("button", { type: "button", className: "chat-ghost-action sse-copy-btn" }, "복사");
    copyBtn.addEventListener("click", () => copyWithFeedback(o.answer || "", copyBtn, "복사"));

    const upBtn = el("button", { type: "button", className: "chat-ghost-action", "aria-pressed": "false", title: "답변이 도움이 되었음" }, "도움됨");
    const downBtn = el("button", { type: "button", className: "chat-ghost-action", "aria-pressed": "false", title: "근거·정확도 보완 필요" }, "보완 필요");
    const setVote = (dir) => {
      const nextUp = dir === "up" && upBtn.getAttribute("aria-pressed") !== "true";
      const nextDown = dir === "down" && downBtn.getAttribute("aria-pressed") !== "true";
      upBtn.setAttribute("aria-pressed", String(nextUp));
      upBtn.classList.toggle("is-active", nextUp);
      downBtn.setAttribute("aria-pressed", String(nextDown));
      downBtn.classList.toggle("is-active", nextDown);
      if (typeof window.fdaiShowToast === "function") {
        window.fdaiShowToast(nextUp ? "긍정 피드백을 기록했습니다." : nextDown ? "보완 요청 피드백을 기록했습니다." : "피드백 선택을 해제했습니다.");
      }
    };
    upBtn.addEventListener("click", () => setVote("up"));
    downBtn.addEventListener("click", () => setVote("down"));

    const reaskBtn = el("button", { type: "button", className: "chat-ghost-action" }, "다시 질문");
    reaskBtn.addEventListener("click", () => {
      if (typeof o.onQuickAsk === "function" && o.userText) o.onQuickAsk(o.userText);
    });

    const techPanel = el("div", { className: "chat-tech-popover", hidden: true }, [
      el("div", { className: "drawer-tech-list" }, [
        el("div", { className: "drawer-tech-row" }, [el("span", null, "요청 ID"), el("code", null, o.reqId || "req-chat")]),
        el("div", { className: "drawer-tech-row" }, [el("span", null, "세션 ID"), el("code", null, o.sessionId || "active")]),
        el("div", { className: "drawer-tech-row" }, [el("span", null, "데이터 출처"), el("code", null, o.source || "console-v4-rust")]),
        el("div", { className: "drawer-tech-row" }, [el("span", null, "측정 상태"), el("code", null, o.measurement || "measured")]),
        el("div", { className: "drawer-tech-row" }, [el("span", null, "정책 경계"), el("code", null, o.policyGuard || "read_only_enforced")]),
        o.timeLabel ? el("div", { className: "drawer-tech-row" }, [el("span", null, "기록 시각"), el("code", null, o.timeLabel)]) : null,
      ]),
    ]);

    const techBtn = el("button", { type: "button", className: "chat-ghost-action", "aria-expanded": "false" }, "기술 상세 ⌄");
    techBtn.addEventListener("click", () => {
      techPanel.hidden = !techPanel.hidden;
      techBtn.setAttribute("aria-expanded", String(!techPanel.hidden));
    });

    const buttons = o.userText && typeof o.onQuickAsk === "function"
      ? [copyBtn, upBtn, downBtn, reaskBtn, techBtn]
      : [copyBtn, upBtn, downBtn, techBtn];
    return { bar: el("div", { className: "chat-action-bar" }, buttons), techPanel };
  }

  /* 6. Render a Persisted Turn (on session reload / switching) */
  function renderStoredTurn(container, turn, opts) {
    if (!container || !turn) return;
    const o = opts || {};
    const timeLabel = localClockShort(turn.recorded_at || Date.now());

    container.appendChild(
      el("div", { className: "chat-turn-user", "data-sse-turn": "1" }, [
        el("div", { className: "chat-turn-meta" }, [
          el("span", null, "운영자"),
          el("span", null, `${timeLabel} KST`),
        ]),
        el("div", { className: "chat-bubble-user" }, String(turn.user_message || "")),
      ])
    );

    const traj = createTrajectoryWidget();
    const refs = createReferenceRail({ live: false });
    if (Array.isArray(turn.trajectory) && turn.trajectory.length) {
      traj.setAll(turn.trajectory, true);
      refs.ingestAll(turn.trajectory);
    } else {
      traj.el.hidden = true;
    }
    refs.setCitations(Array.isArray(turn.citations) ? turn.citations.length : null);


    const proseWrap = el("div", { className: "agent-prose chat-md" });
    const evidenceWrap = el("div", { "data-sse-evidence": "" });
    const linker = createEvidenceLinker(proseWrap, evidenceWrap);
    const highlightCite = (num) => {
      linker.select(num, "chip");
      if (typeof o.onCitationClick === "function") o.onCitationClick(num);
    };
    renderMarkdownToNode(proseWrap, turn.assistant_answer || "", { streaming: false, onCitationClick: highlightCite });
    evidenceWrap.replaceChildren(
      buildEvidenceFragment(
        {
          measurement_state: turn.measurement_status || "not-measured",
          citations: turn.citations || [],
          proposal_draft: turn.proposal_draft || null,
          followups: turn.followups || [],
        },
        { selectedNode: turn.selected_node, onQuickAsk: o.onQuickAsk }
      )
    );

    linker.setData(turn.citations || [], turn.measurement_status || "not-measured");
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
    flow.setSteps(Array.isArray(turn.trajectory) ? turn.trajectory : []);
    flow.setRespond(storedAnswer.trim() ? "done" : "unknown", storedAnswer.trim() ? storedAnswer.length : null);
    flow.setVerify({
      measurement: turn.measurement_status || "not-measured",
      citations: Array.isArray(turn.citations) ? turn.citations.length : null,
      guard: turn.policy_guard || "",
    });

    const isMeasured = turn.measurement_status === "measured";
    const srcLabel = turn.source === "postgres-direct" ? "로컬 DB 실측" : isMeasured ? "운영 서비스 실측" : "미측정 · 조회 전용";
    const actionUi = buildTurnActionBar({
      answer: turn.assistant_answer || "",
      userText: turn.user_message || "",
      reqId: turn.request_id || "stored-turn",
      sessionId: turn.session_id || o.sessionId || "active",
      source: turn.source || "console-v4-rust",
      measurement: turn.measurement_status || "not-measured",
      policyGuard: turn.policy_guard || "read_only_enforced",
      timeLabel: turn.recorded_at_kst || `${timeLabel} KST`,
      onQuickAsk: o.onQuickAsk,
    });

    container.appendChild(
      el("div", { className: "chat-turn-agent", "data-sse-turn": "1" }, [
        el("div", { className: "chat-turn-meta" }, [
          el("span", { className: "chat-agent-id" }, [
            el("img", { src: "/agent-icons/bragi.svg", alt: "", width: "16", height: "16" }),
            el("strong", null, "Bragi"),
          ]),
          makeBadge(isMeasured ? "tone-live" : "tone-human", srcLabel, true),
        ]),
        flow.el,
        traj.el,
        refs.el,
        proseWrap,
        evidenceWrap,
        el("div", { className: "sse-turn-foot" }, [actionUi.bar, actionUi.techPanel]),
      ])
    );
  }

  /* 7. Primary Unified Streaming Turn Executor (POST /api/v4/chat/stream) */
  async function streamTurn(params) {
    const p = params || {};
    const rawText = String(p.message || "").trim();
    if (!rawText) return { ok: false, reason: "empty" };
    const text = rawText.length > MAX_PROMPT_CHARS ? rawText.slice(0, MAX_PROMPT_CHARS) : rawText;

    const transcriptEl = p.transcriptEl || document.getElementById("chatTranscriptInner");
    const scrollerEl = p.scrollerEl || document.getElementById("chatTranscript");
    if (!transcriptEl) return { ok: false, reason: "missing_transcript" };

    // Remove welcome/empty placeholder card when first real message is sent
    transcriptEl.querySelectorAll("[data-chat-welcome], [data-chat-empty-state]").forEach((n) => n.remove());

    const nowClock = localClockShort(Date.now());
    const userTurnNodes = [
      el("div", { className: "chat-turn-meta" }, [
        el("span", null, "운영자"),
        el("span", null, `${nowClock} KST`),
      ]),
    ];
    if (Array.isArray(p.attachments) && p.attachments.length) {
      userTurnNodes.push(el("div", { className: "chat-turn-meta" }, `첨부: ${p.attachments.join(", ")}`));
    }
    userTurnNodes.push(el("div", { className: "chat-bubble-user" }, text));
    transcriptEl.appendChild(el("div", { className: "chat-turn-user", "data-sse-turn": "1" }, userTurnNodes));

    const badgeEl = makeBadge("tone-sre", "온톨로지 · 근거 조회 중…", true, { "data-sse-state-badge": "" });
    Shimmer.markStreaming(badgeEl, true);
    Shimmer.pulse(badgeEl);

    const trajWidget = createTrajectoryWidget();
    const refsRail = createReferenceRail({ live: true });
    const proseWrap = el("div", { className: "agent-prose chat-md", "data-sse-prose": "" });
    const skeletonEl = createAnswerSkeleton();
    proseWrap.appendChild(skeletonEl);

    const evidenceEl = el("div", { "data-sse-evidence": "", hidden: true });
    const footEl = el("div", { className: "sse-turn-foot", "data-sse-foot": "", hidden: true });
    const flowUi = createStageFlow({
      live: true,
      targets: {
        gather: () => refsRail.el,
        judge: () => trajWidget.el,
        respond: () => proseWrap,
        verify: () => (evidenceEl.hidden ? null : evidenceEl.querySelector("[data-citations-box]")),
      },
    });
    const linker = createEvidenceLinker(proseWrap, evidenceEl);
    let lastCitations = null;

    const agentTurn = el("div", { className: "chat-turn-agent", "data-sse-turn": "1" }, [
      el("div", { className: "chat-turn-meta" }, [
        el("span", { className: "chat-agent-id" }, [
          el("img", { src: "/agent-icons/bragi.svg", alt: "", width: "16", height: "16" }),
          el("strong", null, "Bragi"),
        ]),
        badgeEl,
      ]),
      flowUi.el,
      trajWidget.el,
      refsRail.el,
      proseWrap,
      evidenceEl,
      footEl,
    ]);
    transcriptEl.appendChild(agentTurn);
    if (scrollerEl) scrollerEl.scrollTop = scrollerEl.scrollHeight;

    const highlightCitation = (num) => {
      linker.select(num, "chip");
      if (typeof p.onCitationClick === "function") p.onCitationClick(num);
    };

    const streamBuf = createSmoothStreamBuffer(proseWrap, scrollerEl, highlightCitation);
    const reqBody = {
      message: text,
      session_id: p.sessionId || "active",
      mode: p.mode || "operator",
      tier: p.tier || "auto",
      context: p.context || "AI 채팅",
      selected_node: p.selectedNode || "active-scope",
      busy_mode: p.busyMode || "queue",
      attachments: Array.isArray(p.attachments) ? p.attachments : [],
    };

    let lastMeta = {};
    let lastMeasurement = "not-measured";
    let lastRequestId = "";
    let lastPolicyGuard = "read_only_enforced";
    let resolvedSessionId = reqBody.session_id;
    let firstDeltaSeen = false;
    let pendingDonePayload = null;

    if (p.signal && typeof p.signal.addEventListener === "function") {
      p.signal.addEventListener(
        "abort",
        () => {
          streamBuf.abort();
        },
        { once: true },
      );
    }

    const finalizeTurnUi = (payload) => {
      if (!payload) return;
      trajWidget.complete();
      refsRail.settle("complete");

      const finalAns = String(payload.answer || streamBuf.getText());
      const ms = payload.measurement_status || payload.measurement_state || lastMeasurement;
      const guard = String(payload.policy_guard || lastPolicyGuard);
      const reqId = String(payload.request_id || lastRequestId || "");
      const srcName = String(payload.source || "console-v4-rust");
      if (payload.session_id) resolvedSessionId = String(payload.session_id);
      const isMeasured = ms === "measured";
      const isBlocked = guard === "read_only_mutation_blocked";
      const isPgDirect = srcName === "postgres-direct";

      Shimmer.markStreaming(badgeEl, false);
      if (isBlocked) {
        setBadge(badgeEl, "tone-sec", "직접 변경 차단 · 조회 전용", true);
      } else if (isMeasured && isPgDirect) {
        setBadge(badgeEl, "tone-live", "로컬 DB 실측", true);
      } else if (isMeasured) {
        setBadge(badgeEl, "tone-live", "운영 서비스 실측", true);
      } else {
        setBadge(badgeEl, "tone-human", "미측정 · 조회 전용", true);
      }
      Shimmer.pulse(badgeEl);

      if (evidenceEl.childElementCount > 0) {
        evidenceEl.hidden = false;
        evidenceEl.classList.add("chat-reveal-in");
      }

      const actionUi = buildTurnActionBar({
        answer: finalAns,
        userText: text,
        reqId: reqId || "req-chat",
        sessionId: resolvedSessionId,
        source: srcName,
        measurement: ms,
        policyGuard: guard,
        onQuickAsk: p.onQuickAsk,
      });

      footEl.replaceChildren(actionUi.bar, actionUi.techPanel);
      footEl.hidden = false;
      footEl.classList.add("chat-reveal-in");

      linker.setData(lastCitations || [], ms);
      flowUi.setSteps(trajWidget.getSteps());
      flowUi.setRespond("done", finalAns.length);
      flowUi.setVerify({ measurement: ms, citations: lastCitations ? lastCitations.length : null, guard });
      flowUi.settle("complete");

      if (typeof p.onEvent === "function") p.onEvent("done", payload);
      window.fdaiTip?.enhance?.(agentTurn);
      if (scrollerEl) scrollerEl.scrollTop = scrollerEl.scrollHeight;
    };

    const handleEvent = (evName, payload) => {
      if (!payload || typeof payload !== "object") return;
      if (evName === "meta") {
        lastMeta = payload;
        lastMeasurement = payload.measurement_status || payload.measurement_state || "not-measured";
        lastRequestId = String(payload.request_id || "");
        lastPolicyGuard = String(payload.policy_guard || "read_only_enforced");
        if (payload.session_id) resolvedSessionId = String(payload.session_id);
        if (typeof p.onEvent === "function") p.onEvent("meta", payload);
      } else if (evName === "trajectory") {
        trajWidget.upsertStep(payload);
        refsRail.ingestStep(payload);
        flowUi.setSteps(trajWidget.getSteps());
        if (payload.phase === "prompt_assembly") {
          setBadge(badgeEl, "tone-sre", "프롬프트 조립 · 답변 생성 중…", true);
        }
        if (typeof p.onEvent === "function") p.onEvent("trajectory", payload);
      } else if (evName === "step") {
        if (payload.label != null) refsRail.setActivity(payload.label);
        if (typeof p.onEvent === "function") p.onEvent("step", payload);
      } else if (evName === "delta") {
        if (!firstDeltaSeen) {
          firstDeltaSeen = true;
          skeletonEl.remove();
          setBadge(badgeEl, "tone-live", "답변 스트리밍 중…", true);
          flowUi.setRespond("running", null);
        }
        streamBuf.push(payload.text || "");
        if (typeof p.onEvent === "function") p.onEvent("delta", payload);
      } else if (evName === "evidence") {
        if (Array.isArray(payload.trajectory) && payload.trajectory.length) {
          trajWidget.setAll(payload.trajectory, true);
          refsRail.ingestAll(payload.trajectory);
        }
        refsRail.setCitations(Array.isArray(payload.citations) ? payload.citations.length : null);
        evidenceEl.replaceChildren(
          buildEvidenceFragment(payload, {
            selectedNode: reqBody.selected_node,
            onQuickAsk: p.onQuickAsk,
            openSources: true,
          })
        );
        lastCitations = Array.isArray(payload.citations) ? payload.citations : null;
        linker.setData(lastCitations || [], payload.measurement_state || payload.measurement_status || lastMeasurement);
        flowUi.setSteps(trajWidget.getSteps());
        evidenceEl.querySelectorAll(".sse-discussion-grid, .chat-proposal, .cs-disclosure").forEach((c) => {
          Shimmer.border(c);
        });
        if (typeof p.onEvent === "function") p.onEvent("evidence", payload);
        window.fdaiTip?.enhance?.(evidenceEl);
      } else if (evName === "done") {
        if (!firstDeltaSeen) {
          firstDeltaSeen = true;
          skeletonEl.remove();
        }
        pendingDonePayload = payload;
      }
    };

    try {
      const resp = await fetch("/api/v4/chat/stream", {
        method: "POST",
        headers: {
          "Content-Type": "application/json",
          Accept: "text/event-stream",
        },
        body: JSON.stringify(reqBody),
        signal: p.signal,
      });
      if (!resp.ok || !resp.body) {
        throw new Error(`HTTP ${resp.status}`);
      }
      const reader = resp.body.getReader();
      const decoder = new TextDecoder("utf-8");
      let buffer = "";

      while (true) {
        const { value, done } = await reader.read();
        if (done) break;
        buffer += decoder.decode(value, { stream: true });
        if (buffer.length > MAX_SSE_BUFFER_CHARS) {
          throw new Error("SSE buffer limit exceeded");
        }
        const frames = buffer.split(/\r?\n\r?\n/);
        buffer = frames.pop() || "";
        for (const frame of frames) {
          let evName = "message";
          const dataLines = [];
          for (const rawLine of frame.split(/\r?\n/)) {
            if (rawLine.startsWith("event:")) evName = rawLine.slice(6).trim();
            else if (rawLine.startsWith("data:")) dataLines.push(rawLine.slice(5).trimStart());
          }
          if (dataLines.length) {
            try {
              handleEvent(evName, JSON.parse(dataLines.join("\n")));
            } catch (_e) {
              // Ignore keepalive comments
            }
          }
        }
      }
      if (!firstDeltaSeen) {
        firstDeltaSeen = true;
        skeletonEl.remove();
      }
      const finalAns = String((pendingDonePayload && pendingDonePayload.answer) || streamBuf.getText());
      await streamBuf.finish(finalAns);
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
      };
    } catch (err) {
      skeletonEl.remove();
      Shimmer.markStreaming(badgeEl, false);
      {
        const interrupted = err && err.name === "AbortError" ? "aborted" : "failed";
        trajWidget.settle(interrupted);
        refsRail.settle(interrupted);
        flowUi.settle(interrupted);
      }
      if (err && err.name === "AbortError") {
        setBadge(badgeEl, "tone-neutral", "중단됨", true);
        streamBuf.abort("응답 생성이 사용자 요청으로 중단되었습니다.");
        return { ok: false, aborted: true, sessionId: resolvedSessionId };
      }
      badgeEl.setAttribute("role", "alert");
      setBadge(badgeEl, "tone-sec", "응답 연결 오류 · 미측정", true);
      streamBuf.abort("실시간 응답 채널에 연결하지 못했습니다. 미측정 상태를 유지합니다.");
      return { ok: false, error: String(err), sessionId: resolvedSessionId };
    } finally {
      if (scrollerEl) scrollerEl.scrollTop = scrollerEl.scrollHeight;
    }
  }

  window.fdaiChatEngine = {
    el,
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
    streamTurn,
  };
})();
