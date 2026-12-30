// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

  /* 3. Smooth streaming (part of the chat-engine IIFE).
     The model endpoint checks its output in blocks, so text arrives as about 150 characters every
     0.4-1 s. Painting each block at once looks like stutter. The pacer spreads a block over the time
     until the next one is expected, and the tail that is left at the end drains in at most 0.7 s.
     Reduced motion and hidden tabs show the text as it arrives. */

  // <stream-pacing>
  const STREAM_MIN_RATE = 0.04; // characters per millisecond
  const STREAM_DRAIN_MAX_MS = 700;

  function createStreamPacer() {
    let rate = 0;
    let gapMs = 450;
    let burstTs = null;
    let drainUntil = null;
    return {
      /* Chunks less than 60 ms apart belong to one block. */
      arrive(now) {
        if (burstTs !== null) {
          const gap = now - burstTs;
          if (gap < 60) return;
          gapMs = gapMs * 0.6 + Math.max(120, Math.min(1100, gap)) * 0.4;
        }
        burstTs = now;
      },
      /* No more text comes: show the rest at an even speed. */
      drain(now, backlog) {
        drainUntil = now + Math.max(120, Math.min(STREAM_DRAIN_MAX_MS, backlog * 2));
      },
      /* Number of characters (with a fraction) to add in a frame of dt milliseconds. */
      step(now, dt, backlog) {
        if (backlog <= 0) return 0;
        if (drainUntil !== null) return Math.min(backlog, (backlog * dt) / Math.max(dt, drainUntil - now + dt));
        const left = Math.max(180, burstTs + gapMs * 1.1 - now);
        const want = backlog / left;
        rate = rate ? rate + (want - rate) * (1 - Math.exp(-dt / 140)) : want;
        rate = Math.max(STREAM_MIN_RATE, rate);
        return Math.min(backlog, rate * dt);
      },
    };
  }

  /* Never cut inside a surrogate pair, a joined emoji or a combining mark. */
  function streamCutIndex(text, index) {
    let i = Math.max(0, Math.min(text.length, Math.floor(index)));
    while (i > 0 && i < text.length) {
      const prev = text.charCodeAt(i - 1);
      const next = text.charCodeAt(i);
      const splitsPair = prev >= 0xd800 && prev <= 0xdbff;
      const joins = prev === 0x200d || next === 0x200d || next === 0xfe0f || (next >= 0x0300 && next <= 0x036f);
      const skinTone = next === 0xd83c && text.charCodeAt(i + 1) >= 0xdffb;
      if (!splitsPair && !joins && !skinTone) break;
      i += 1;
    }
    return i;
  }

  /* What can be shown of a Markdown text that is still being written. Only the last line can hold an
     unfinished marker: it is closed when it already has content and held back when it has none. */
  function healStreamingMarkdown(text) {
    const cut = text.lastIndexOf("\n") + 1;
    const head = text.slice(0, cut);
    let line = text.slice(cut);
    const fences = head.split("\n").filter((l) => l.trim().startsWith("```")).length;
    if (fences % 2 === 1) return /^\s*`{1,3}\s*$/.test(line) ? head : text;
    if (/^\s*(`{1,3}[\w-]*|#{1,4}|[-*_]+|\d{1,3}\.?|>)\s*$/.test(line)) line = "";

    // A table appears with its separator. Its last row grows, with empty cells until they are written.
    let columns = 0;
    if (!line.trim() || line.trimStart().startsWith("|")) {
      const rows = head.replace(/\n$/, "").split("\n");
      let start = rows.length;
      while (start > 0 && rows[start - 1].trim().startsWith("|")) start -= 1;
      const separated = start + 1 < rows.length && /^\|\s*[-:]+/.test(rows[start + 1].trim());
      if (start < rows.length && !separated) return start ? `${rows.slice(0, start).join("\n")}\n` : "";
      if (!separated || line.trim().length < 2) return head;
      columns = rows[start].trim().replace(/^\||\|$/g, "").split("|").length;
    }

    // Links, citations and console routes turn into buttons only when they are complete.
    line = line
      .replace(/\[[^\]\n]{0,72}(?:\](?:\([^)\n]{0,96})?)?$/, "")
      .replace(/\(\s*`?\/[^)\n]{0,96}$/, "")
      .replace(/(^|[^A-Za-z0-9_.:/])\/[\w/?=&%.-]*$/, "$1");
    if ((line.split("`").length - 1) % 2 === 1) {
      const open = line.lastIndexOf("`");
      const code = line.slice(open + 1);
      line = !code.trim() || code.startsWith("/") ? line.slice(0, open) : `${line}\``;
    }
    line = line.replace(/([^*]|^)\*$/, "$1");
    if ((line.split("**").length - 1) % 2 === 1) {
      const open = line.lastIndexOf("**");
      line = line.slice(open + 2).trim() ? `${line.trimEnd()}**` : line.slice(0, open);
    }
    if (columns) {
      const cells = line.trim().slice(1).split("|").slice(0, columns);
      while (cells.length < columns) cells.push("");
      line = `|${cells.map((c) => (c.trim() ? c : " \u200b ")).join("|")}|`;
    }
    return head + line;
  }
  // </stream-pacing>

  const STREAM_FADE_MS = 220;
  const FOLLOW_MAX_LAG_PX = 80;

  /* Keeps the newest line in view and lets go as soon as the reader scrolls up. A page with its own
     scroll state passes { element, isPinned } in place of the element. */
  function createScrollFollower(scroller) {
    const node = scroller && scroller.element ? scroller.element : scroller;
    if (!node || typeof node.addEventListener !== "function") {
      return { step: () => false, settle() {}, dispose() {} };
    }
    const pagePinned = () => typeof scroller.isPinned !== "function" || scroller.isPinned();
    const bottomGap = () => node.scrollHeight - node.clientHeight - node.scrollTop;
    let following = true;
    let lastTop = node.scrollTop;
    let lastHeight = node.scrollHeight;
    const onWheel = (ev) => {
      if (ev.deltaY < 0 && node.scrollTop > 0) following = false;
    };
    const onScroll = () => {
      const top = node.scrollTop;
      // Content that became shorter also moves the view up. That is not the reader.
      const shrank = node.scrollHeight < lastHeight;
      if (top < lastTop - 1 && bottomGap() > 1 && !shrank) following = false;
      else if (top > lastTop && bottomGap() <= 24) following = true;
      lastTop = top;
      lastHeight = node.scrollHeight;
    };
    node.addEventListener("wheel", onWheel, { passive: true });
    node.addEventListener("scroll", onScroll, { passive: true });

    const step = (dt) => {
      if (!following || !pagePinned()) return false;
      lastTop = node.scrollTop;
      lastHeight = node.scrollHeight;
      const gap = bottomGap();
      if (gap < 1) return false;
      const jump = preferReducedMotion() || document.hidden ? gap : Math.max(0, gap - FOLLOW_MAX_LAG_PX);
      const eased = (gap - jump) * (1 - Math.exp(-dt / 70));
      // The chat page sets `scroll-behavior: smooth`, which would restart its own animation every frame.
      node.scrollTo({ top: node.scrollTop + Math.max(1, jump + eased), behavior: "instant" });
      lastTop = node.scrollTop;
      return bottomGap() >= 1;
    };
    return {
      step,
      /* Close the remaining distance, and follow what the page still adds after the turn. */
      settle() {
        const until = Date.now() + 700;
        let last = 0;
        const tick = (ts) => {
          step(last ? Math.min(50, ts - last) : 16);
          last = ts;
          if (Date.now() < until) window.requestAnimationFrame(tick);
          else this.dispose();
        };
        if (document.hidden) {
          step(16);
          this.dispose();
        } else {
          window.requestAnimationFrame(tick);
        }
      },
      dispose() {
        node.removeEventListener("wheel", onWheel);
        node.removeEventListener("scroll", onScroll);
      },
    };
  }

  /* Fades in the text that the last frames added. A CSS animation with a negative delay carries the
     age, so a rebuilt block continues its fade and a finished block needs no more work. */
  function fadeFreshText(container, firstBuilt, marks, now) {
    let offset = 0;
    for (let i = 0; i < firstBuilt; i += 1) offset += container.childNodes[i].textContent.length;
    for (let i = firstBuilt; i < container.childNodes.length; i += 1) {
      const walker = document.createTreeWalker(container.childNodes[i], NodeFilter.SHOW_TEXT);
      const nodes = [];
      while (walker.nextNode()) nodes.push(walker.currentNode);
      for (const node of nodes) {
        const text = node.data;
        const end = offset + text.length;
        if (end > marks[0].from) {
          const frag = document.createDocumentFragment();
          let pos = offset;
          for (let k = 0; k < marks.length && pos < end; k += 1) {
            if (marks[k].from > pos) {
              const plainEnd = Math.min(end, marks[k].from);
              frag.append(text.slice(pos - offset, plainEnd - offset));
              pos = plainEnd;
            }
            const freshEnd = Math.min(end, k + 1 < marks.length ? marks[k + 1].from : end);
            if (freshEnd > pos) {
              frag.append(
                el("span", { className: "ed-fresh", style: `animation-delay:-${Math.round(now - marks[k].ts)}ms` }, text.slice(pos - offset, freshEnd - offset))
              );
              pos = freshEnd;
            }
          }
          node.replaceWith(frag);
        }
        offset = end;
      }
    }
    return offset;
  }

  function unwrapFreshText(container) {
    const parents = new Set();
    container.querySelectorAll(".ed-fresh").forEach((span) => {
      parents.add(span.parentNode);
      span.replaceWith(...span.childNodes);
    });
    parents.forEach((parent) => parent.normalize());
  }

  const liveStreamBuffers = new Set();
  document.addEventListener("visibilitychange", () => {
    liveStreamBuffers.forEach((buf) => buf.onVisibility());
  });

  function createSmoothStreamBuffer(proseNode, follower, onCitationClick) {
    let targetText = "";
    let shown = 0;
    let pacer = createStreamPacer();
    let marks = [];
    let visibleLen = 0;
    let rafId = null;
    let lastFrameTs = 0;
    let rewriting = false;
    let rewriteText = "";
    let finalText = null;
    let completeTimer = null;
    let closing = false;
    let settled = false;
    let resolveFinish = null;
    let api = null;

    const nowMs = () => window.performance.now();
    const instant = () => document.hidden || preferReducedMotion();
    const stopFrame = () => {
      if (rafId) window.cancelAnimationFrame(rafId);
      rafId = null;
      lastFrameTs = 0;
    };
    const schedule = () => {
      if (!rafId && !settled && !document.hidden) rafId = window.requestAnimationFrame(renderFrame);
    };

    const paint = (now) => {
      const whole = shown >= targetText.length;
      const raw = whole ? targetText : targetText.slice(0, streamCutIndex(targetText, shown));
      const firstBuilt = renderMarkdownToNode(proseNode, whole && finalText !== null ? raw : healStreamingMarkdown(raw), {
        streaming: true,
        onCitationClick,
      });
      if (instant()) return;
      marks = marks.filter((m) => now - m.ts < STREAM_FADE_MS);
      marks.push({ from: visibleLen, ts: now });
      visibleLen = fadeFreshText(proseNode, firstBuilt, marks, now);
    };

    /* The text is complete on screen: put the checked answer in place and end the turn. */
    const complete = () => {
      if (settled) return;
      settled = true;
      stopFrame();
      window.clearTimeout(completeTimer);
      liveStreamBuffers.delete(api);
      unwrapFreshText(proseNode);
      // Together with the checked text, so that what stays the same only gets its full colour.
      proseNode.classList.remove("is-draft");
      if (finalText) {
        const streamed = targetText.trimEnd();
        const revealClass = streamed && streamed !== finalText && !instant() ? "ed-block-in" : "";
        const at = streamed ? finalText.indexOf(streamed) : -1;
        targetText = finalText;
        // A notice before the text goes in first, so that the text itself is not rebuilt.
        if (at > 0) {
          renderMarkdownToNode(proseNode, finalText.slice(0, at + streamed.length), { streaming: true, onCitationClick, revealClass });
        }
        renderMarkdownToNode(proseNode, finalText, {
          streaming: false,
          onCitationClick,
          revealClass,
        });
      }
      if (resolveFinish) resolveFinish();
    };

    function renderFrame(ts) {
      rafId = null;
      if (settled) return;
      const dt = lastFrameTs ? Math.max(4, Math.min(80, ts - lastFrameTs)) : 16;
      lastFrameTs = ts;
      const now = nowMs();
      const backlog = targetText.length - shown;
      if (backlog > 0) {
        const before = Math.floor(shown);
        shown = Math.min(targetText.length, shown + pacer.step(now, dt, backlog));
        if (targetText.length - shown < 0.01) shown = targetText.length;
        if (Math.floor(shown) !== before) paint(now);
      }
      const scrolling = follower.step(dt);
      if (shown < targetText.length || scrolling) {
        schedule();
      } else {
        lastFrameTs = 0;
      }
      if (finalText !== null && !closing && shown >= targetText.length) {
        // Let the last characters finish their fade before the turn's cards appear.
        closing = true;
        window.clearTimeout(completeTimer);
        completeTimer = window.setTimeout(complete, STREAM_FADE_MS);
      }
    }

    const showAll = () => {
      shown = targetText.length;
      marks = [];
      paint(nowMs());
      visibleLen = proseNode.textContent.length;
      follower.step(1000);
    };

    api = {
      push(chunk) {
        if (settled || finalText !== null) return;
        let s = String(chunk || "");
        if (rewriting) {
          rewriteText += s;
          return;
        }
        if (!targetText) s = s.trimStart();
        if (!s) return;
        proseNode.classList.add("is-draft");
        targetText += s;
        pacer.arrive(nowMs());
        if (document.hidden) return;
        if (instant()) showAll();
        else schedule();
      },
      /* The shown draft failed its evidence check. It stays where it is, still as a draft, while the
         rewrite arrives out of sight. finish() then replaces only the parts that changed. */
      restart() {
        if (settled || !targetText) return;
        rewriting = true;
        rewriteText = "";
      },
      /* Resolves when the whole checked answer is on screen. */
      finish(answer) {
        if (settled) return Promise.resolve();
        finalText = typeof answer === "string" && answer.trim() ? answer.trim() : api.getText().trim();
        const done = new Promise((resolve) => { resolveFinish = resolve; });
        // Continue into the checked answer when it agrees with everything already shown.
        const agrees = finalText.startsWith(targetText.slice(0, Math.ceil(shown)));
        if (agrees && !rewriting) targetText = finalText;
        const backlog = targetText.length - shown;
        const addsNotice = finalText.includes(targetText.trimEnd());
        if (instant() || rewriting || !(agrees || addsNotice)) {
          complete();
          return done;
        }
        pacer.drain(nowMs(), backlog);
        // A covered window can stop animation frames without reporting a hidden tab.
        completeTimer = window.setTimeout(complete, STREAM_DRAIN_MAX_MS + STREAM_FADE_MS + 400);
        if (backlog > 0) schedule();
        else {
          window.clearTimeout(completeTimer);
          completeTimer = window.setTimeout(complete, marks.length ? STREAM_FADE_MS : 0);
        }
        return done;
      },
      abort(fallbackMsg) {
        if (settled) return;
        if (finalText !== null) {
          complete();
          return;
        }
        settled = true;
        stopFrame();
        liveStreamBuffers.delete(api);
        // An answer that was stopped was never checked, so it keeps the look of a draft.
        const seen = healStreamingMarkdown(targetText.slice(0, streamCutIndex(targetText, shown)));
        renderMarkdownToNode(proseNode, seen || fallbackMsg || "", { streaming: false, onCitationClick });
        unwrapFreshText(proseNode);
      },
      /* Hidden tab: stop the frame loop. Visible again: show what arrived at once, then resume. */
      onVisibility() {
        if (settled) return;
        if (document.hidden) {
          stopFrame();
          if (finalText !== null) complete();
        } else if (targetText.length > shown) {
          showAll();
        }
      },
      getText() {
        return settled ? targetText : rewriteText || targetText;
      },
    };
    liveStreamBuffers.add(api);
    return api;
  }

