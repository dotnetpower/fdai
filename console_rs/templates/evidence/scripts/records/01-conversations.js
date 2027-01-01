// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

    /* ---- past conversations: what was asked in this Console, and what FDAI sent to other channels ---- */
    const CV_KINDS = { asked: ["물어본 대화", "Asked in the Console"], sent: ["FDAI가 보낸 알림", "Sent by FDAI"] };
    const CV_STATES = {
      delivered: { name: ["전달됨", "Delivered"], tone: "live" }, pending: { name: ["보내는 중", "Sending"], tone: "neutral" }, queued: { name: ["보내는 중", "Sending"], tone: "neutral" }, sending: { name: ["보내는 중", "Sending"], tone: "neutral" },
      failed: { name: ["전달 실패", "Not delivered"], tone: "sec" }, abandoned: { name: ["전달 실패", "Not delivered"], tone: "sec" }, ambiguous: { name: ["전달 여부 모름", "Delivery unknown"], tone: "human" },
    };
    const CV_CHANNELS = { web: ["웹 콘솔", "Web Console"], teams: ["Microsoft Teams", "Microsoft Teams"], slack: ["Slack", "Slack"] };
    /** The server lists at most this many conversations, newest first. */
    const CV_LIMIT = 200;
    const cv = { q: "", mode: "terms", kind: "all", ctx: false, page: 1, sent: null, sentError: false, found: null, list: null };

    const cvList = "/api/v1/chat/sessions?filter=user";
    /** The screen a conversation started on, without the notes that the Console adds for the AI. */
    function cvStart(raw) {
      const text = String(raw || "").replace(/\s*·?\s*\[focus:[^\]]*\]?/g, "").replace(/\s*\([^)]*=[^)]*\)?/g, "").trim();
      // The server fills in this second value when a conversation did not start on a screen.
      if (/^(온톨로지|Ontology) · 활성 스코프$/.test(text)) return gcTx("AI 채팅", "AI Chat");
      // Older conversations kept a shortened subscription code instead of a name.
      return text === "overview" ? gcTx("전체 현황", "Overview") : text.replace(/scope-[0-9a-f]+…?/gi, (code) => (code.length === 22 ? window.FdaiParts.where.wholeName(code) : gcTx("구독 하나", "one subscription")));
    }
    function cvAsked(s) {
      const id = String(s.session_id || s.id);
      return { id, kind: "asked", title: String(s.title || "").replace(/^\[[^\]]*\]\s*(?=\S{2,}.{14})/, "").trim() || gcTx("제목 없는 대화", "Conversation without a title"), start: cvStart(s.context), at: s.updated_at, turns: Number(s.turn_count) || 0, starred: s.starred === true, raw: s };
    }
    function cvSent(d) {
      const channel = gcT(CV_CHANNELS[String(d.channel_kind || "").toLowerCase()]) || gcTx("다른 채널", "Another channel");
      const plain = /^(Operational posture notification delivered|저장된 내용 요약이 없습니다\.?)$/i.test(String(d.summary || "").trim()) ? "" : String(d.summary || "").trim();
      return { id: String(d.delivery_id || d.id), kind: "sent", title: plain || gcTx(`${channel} 알림`, `${channel} message`), text: plain, channel, state: String(d.state || "").toLowerCase(), tries: Number(d.attempt_count) || 0, error: d.last_error_code || "", at: d.created_at, corr: d.correlation_id || "", conversation: d.conversation_id || "", raw: d };
    }
    const cvScreen = gcScreen({
      id: "conversation-search",
      url: () => cvList,
      usable: (body) => (Array.isArray(body.sessions) ? { sessions: body.sessions.filter((s) => s.record_kind === "user_session") } : null),
      restore() {
        cv.q = rcParam("q") || rcParam("search");
        cv.mode = rcParam("mode") === "phrase" ? "phrase" : "terms";
        const role = rcParam("role");
        cv.kind = CV_KINDS[role] ? role : role === "operator" ? "asked" : role === "assistant" ? "sent" : "all";
        cv.ctx = rcParam("ctx") === "1";
        cv.page = 1;
        cv.list = null;
        cvReadSent();
        cvSearch();
      },
      draw: cvDraw,
      openLinked: (id) => cvOpen(id),
    });
    cvScreen.ask = () => gcTx("최근에 나눈 대화에서 자주 나온 질문을 정리해 줘.", "Summarize what was asked most in the recent conversations.");

    async function cvReadSent() {
      const res = await gcPage.fetch("conversation-search:sent", "/api/v1/evidence/conversations?limit=100");
      if (res?.aborted) return;
      const items = res?.ok ? res.data?.data?.items || res.data?.data?.conversations : null;
      cv.sentError = !Array.isArray(items);
      cv.sent = (items || []).map(cvSent);
      if (cvScreen.state.data) { cvDraw(cvScreen.state); window.FdaiParts.drawer.syncLink(); }
    }
    const cvWords = () => (cv.mode === "phrase" ? [cv.q.trim()] : cv.q.trim().split(/\s+/)).filter(Boolean).slice(0, 6);
    /** The server looks through every question and answer for one text. All words means one look for each word. */
    async function cvSearch() {
      const words = cvWords();
      const key = JSON.stringify(words);
      if (!words.length) { cv.found = null; return; }
      if (cv.found?.key === key && !cv.found.error) return;
      const mine = { key, rows: null, error: false };
      cv.found = mine;
      const answers = await Promise.all(words.map((w, i) => gcPage.fetch(`conversation-search:q${i}`, `${cvList}&q=${encodeURIComponent(w)}`)));
      if (cv.found !== mine) return;
      const lists = answers.map((res) => (res?.ok && Array.isArray(res.data?.sessions) ? res.data.sessions.filter((s) => s.record_kind === "user_session") : null));
      mine.error = lists.some((l) => !l);
      mine.rows = mine.error ? [] : lists[0].filter((s) => lists.every((l) => l.some((o) => o.id === s.id))).map(cvAsked);
      cv.list?.refresh();
    }
    /** Every row that matches the search, of both kinds. `null` while the search runs. */
    function cvMatches() {
      if (cv.q.trim() && !cv.found?.rows) return null;
      const asked = cv.q.trim() ? cv.found.rows : cvScreen.state.data.sessions.map(cvAsked);
      const words = cvWords().map((w) => w.toLowerCase());
      const sent = (cv.sent || []).filter((r) => { const hay = [r.title, r.channel, r.id, r.conversation, r.error, gcT(CV_STATES[r.state]?.name)].join(" ").toLowerCase(); return words.every((w) => hay.includes(w)); });
      return [...asked, ...sent].sort((a, b) => String(b.at || "").localeCompare(String(a.at || "")));
    }
    const cvShown = () => (cvMatches() || []).filter((r) => cv.kind === "all" || r.kind === cv.kind);
    function cvAddress(push) {
      window.FdaiUrlState?.set({ q: cv.q.trim() || null, search: null, mode: cv.mode === "terms" ? null : cv.mode, role: cv.kind === "all" ? null : cv.kind }, { push });
    }
    function cvSeek(patch) {
      Object.assign(cv, patch, { page: 1 });
      cvAddress(false);
      cvSearch();
      cv.list?.refresh();
    }
    function cvReset() {
      Object.assign(cv, { q: "", mode: "terms", kind: "all", ctx: false, page: 1, found: null, list: null });
      window.FdaiUrlState?.set({ q: null, search: null, mode: null, role: null, ctx: null }, { push: true });
      gcDraw(cvScreen);
    }

    /* ---- one conversation ---- */
    /** Marks the searched words in the text that is already on the page. */
    function cvMark(root) {
      const words = cvWords().map((w) => w.replace(/[.*+?^${}()|[\]\\]/g, "\\$&"));
      if (!words.length) return;
      const re = new RegExp(`(${words.join("|")})`, "gi");
      const walk = document.createTreeWalker(root, NodeFilter.SHOW_TEXT);
      const texts = [];
      while (walk.nextNode()) texts.push(walk.currentNode);
      texts.filter((t) => t.data.search(re) >= 0).forEach((t) => t.replaceWith(...t.data.split(re).filter(Boolean).map((part, i, all) => (new RegExp(`^(${words.join("|")})$`, "i").test(part) ? gcEl("mark", null, part) : part))));
    }
    /** Questions and answers stay in their own words; the page translator would change single words in them. */
    function cvAnswer(text) {
      // A stored answer can hold the heading of its sources at the end of the last sentence.
      text = text.replace(/\s*#{1,4}\s*Sources:?[ \t]*/g, `\n\n### ${gcTx("참고한 화면", "Sources")}\n\n`);
      const box = gcEl("div", { className: "rc-answer", "data-i18n-skip": "" });
      box.append(window.FdaiCodeBlock?.renderMarkdown?.(text, { compact: true }) || text);
      return box;
    }
    function cvTurns(turns) {
      const words = cvWords().map((w) => w.toLowerCase());
      const hit = (t) => { const hay = `${t.user_message || ""} ${t.assistant_answer || ""}`.toLowerCase(); return words.some((w) => hay.includes(w)); };
      const some = words.length && turns.some(hit) && !turns.every(hit);
      const box = gcEl("div", { className: "rc-turns" });
      const draw = () => {
        const shown = some && !cv.ctx ? turns.filter(hit) : turns;
        box.replaceChildren(...[
          some ? gcButton(cv.ctx ? gcTx("검색된 부분만 보기", "Only the matching parts") : gcTx(`앞뒤 문맥 펼치기 (${turns.length - shown.length}턴)`, `Show the rest (${turns.length - shown.length})`), () => {
            cv.ctx = !cv.ctx;
            window.FdaiUrlState?.set({ ctx: cv.ctx ? "1" : null });
            draw();
            box.querySelector("button").focus();
          }, { id: "evConvToggleCtx", "aria-expanded": String(cv.ctx), className: "cs-btn cs-btn-sm" }) : null,
          ...shown.map((t) => gcEl("article", { className: "rc-turn" },
            gcEl("div", { className: "rc-turn-head" }, gcEl("strong", null, gcTx("질문", "Question")), gcEl("time", null, gcWhen(t.recorded_at))),
            gcEl("p", { className: "rc-question", "data-i18n-skip": "" }, String(t.user_message || "")),
            gcEl("div", { className: "rc-turn-head" }, gcEl("strong", null, gcTx("답변", "Answer")), gcEl("small", null, t.model ? String(t.model) : gcTx("AI 모델 없이 답함", "Answered without an AI model"))),
            t.assistant_answer ? cvAnswer(String(t.assistant_answer)) : gcEl("p", { className: "gc-note" }, gcTx("답변이 저장되지 않았습니다.", "The answer was not stored.")))),
        ].filter(Boolean));
        cvMark(box);
      };
      draw();
      return box;
    }
    const cvContext = { source_domain: "evidence", source_panel: "conversation-search", entity_kind: "panel", entity_id: "conversation-search" };
    const cvTools = (row) => gcDrawerTools({ id: row.id, kind: row.kind, title: row.title, at: row.at, turns: row.turns, channel: row.channel, state: row.state }, gcTx("대화 요약", "Conversation"), gcTx(`대화 확인: ${row.title}`, `Check the conversation: ${row.title}`), { panel: "conversation-search", conversation_id: row.id, detail: gcWhen(row.at) });

    function cvOpen(rawId, trigger) {
      if (!cvScreen.state.data) return false;
      const id = rcBareId(rawId);
      const all = [...cvScreen.state.data.sessions.map(cvAsked), ...(cv.found?.rows || []), ...(cv.sent || [])];
      const row = all.find((r) => r.id === id) || all.find((r) => r.conversation === id);
      if (!row) return cv.sent ? cvOpenOld(id, trigger) : false;
      return row.kind === "sent" ? cvOpenSent(row, trigger) : cvOpenAsked(row, trigger);
    }
    /** A link to a conversation that is older than the list still opens it. */
    function cvOpenOld(id, trigger) {
      return /^[\w-]{1,64}$/.test(id) ? cvOpenAsked({ id, kind: "asked", title: gcTx("지난 대화", "Past conversation"), start: "", at: "", turns: 0 }, trigger) : false;
    }
    function cvOpenAsked(row, trigger) {
      return window.FdaiParts.drawer.open({
        id: row.id,
        title: row.title,
        badge: { text: gcT(CV_KINDS.asked), tone: "neutral" },
        meta: gcWhen(row.at),
        facts: row.at ? [
          [gcTx("주고받은 횟수", "Questions and answers"), gcTimes(row.turns)],
          [gcTx("시작한 화면", "Started on"), row.start, gcTx("기록이 없습니다", "Not recorded")],
          [gcTx("마지막 대화", "Last message"), gcWhen(row.at)],
        ] : [],
        next: { text: gcTx("더 궁금한 것이 있으면 이 대화에 이어서 물어보세요.", "Ask more in the same conversation."), links: gcLinks({ panel: "chat", label: gcTx("이어서 묻기", "Go on with it"), href: `/chat/sessions/${encodeURIComponent(row.id)}` }) },
        refs: [[gcTx("대화 ID", "Conversation ID"), row.id]],
        context: cvContext,
        pending: [gcTx("대화 내용", "Conversation")],
        async load(signal) {
          const data = await window.FdaiParts.fetchJson(`/api/v1/chat/sessions/${encodeURIComponent(row.id)}/turns`, { signal });
          const turns = Array.isArray(data?.turns) ? data.turns : [];
          return {
            title: data?.title || row.title,
            sections: [
              { title: gcTx("대화 내용", "Conversation"), count: turns.length ? gcTimes(turns.length) : "", node: turns.length ? cvTurns(turns) : null, empty: gcTx("저장된 대화 내용이 없습니다. 삭제된 대화일 수 있습니다.", "Nothing is stored. The conversation may have been deleted.") },
              cvTools({ ...row, title: data?.title || row.title }),
            ],
          };
        },
      }, trigger);
    }
    function cvOpenSent(row, trigger) {
      const state = CV_STATES[row.state] || { name: ["상태 모름", "State unknown"], tone: "neutral" };
      const failed = state.tone === "sec";
      const asked = cvScreen.state.data.sessions.some((s) => String(s.session_id || s.id) === row.conversation);
      return window.FdaiParts.drawer.open({
        id: row.id,
        title: row.title,
        badge: { text: gcT(state.name), tone: state.tone },
        meta: row.channel,
        summary: failed ? gcTx(`${row.channel}(으)로 보내지 못했습니다. ${gcTimes(row.tries)} 시도했습니다.`, `It did not reach ${row.channel}. Tried ${gcTimes(row.tries)}.`) : row.state === "ambiguous" ? gcTx("보냈지만 받았는지 확인하지 못했습니다.", "It was sent, but nobody confirmed that it arrived.") : row.state === "delivered" ? gcTx(`${row.channel}에 전달했습니다.`, `It reached ${row.channel}.`) : gcTx("아직 보내는 중입니다.", "It is still being sent."),
        facts: [
          [gcTx("보낸 곳", "Sent to"), row.channel],
          [gcTx("상태", "State"), gcT(state.name)],
          [gcTx("보낸 때", "Sent at"), gcWhen(row.at), gcTx("기록이 없습니다", "Not recorded")],
          [gcTx("시도한 횟수", "Attempts"), row.tries ? gcTimes(row.tries) : "", gcTx("기록이 없습니다", "Not recorded")],
          failed ? [gcTx("실패 코드", "Error code"), row.error, gcTx("기록이 없습니다", "Not recorded")] : null,
        ].filter(Boolean),
        sections: [{ title: gcTx("보낸 내용", "Message"), text: row.text, empty: gcTx("내용 요약은 저장되지 않았습니다.", "No summary of the message was stored.") }, cvTools(row)],
        next: {
          text: failed ? gcTx("연동 설정에서 이 채널의 연결을 확인하세요.", "Check the connection of this channel under Integrations.") : gcTx("할 일은 없습니다.", "Nothing needs to be done."),
          links: gcLinks(
            failed ? { panel: "settings-integrations", label: gcTx("외부 연동 열기", "Open Integrations"), href: "/settings/integrations" } : null,
            asked ? { panel: "chat", label: gcTx("원래 대화 열기", "Open the conversation"), href: `/chat/sessions/${encodeURIComponent(row.conversation)}` } : null,
            row.corr ? { panel: "trace", label: gcTx("연관 실행 추적 열기", "Open the trace"), href: buildPanelItemUrl("trace", `trace:${row.corr}`) } : null,
            row.corr ? { panel: "audit", label: gcTx("관련 운영 이력 보기", "Show the related history"), href: buildPanelItemUrl("audit", "", { corr: row.corr }) } : null),
        },
        refs: [[gcTx("전달 ID", "Delivery ID"), row.id], [gcTx("대화 ID", "Conversation ID"), row.conversation], [gcTx("추적 ID", "Correlation ID"), row.corr]],
        context: cvContext,
      }, trigger);
    }

    const cvExport = (rows) => rows.map((r) => ({ conversation_id: r.id, kind: gcT(CV_KINDS[r.kind]), title: r.title, channel: r.channel || gcT(CV_CHANNELS.web), state: r.kind === "sent" ? gcT(CV_STATES[r.state]?.name) : "", turns: r.turns || "", at: gcWhen(r.at), correlation_id: r.corr || "" }));
    function cvDraw(st) {
      const parts = window.FdaiParts;
      const host = cvScreen.host();
      const wait = gcWaiting(cvScreen, st, gcTx("대화 기록을 불러오지 못했습니다", "The conversations could not be read"));
      if (wait) { cv.list = null; host.replaceChildren(wait); return; }
      // The search box stays: only a change of the language or a new visit draws it again.
      if (cv.list?.card.isConnected && cv.en === gcPage.en()) { cv.list.refresh(); return; }
      cv.en = gcPage.en();
      const list = rcListCard({
        title: gcTx("지난 대화", "Past conversations"),
        end: gcMore([
          { id: "evConvExportCsv", label: gcTx("목록 CSV 내려받기", "Download the list as CSV"), surface: "download", run: (btn) => { const rows = cvExport(cvShown()); safeExportCsvRows(Object.keys(rows[0] || { conversation_id: "" }), rows.map((r) => Object.values(r)), "conversation-search-export.csv", gcTx(`대화 ${rows.length}건을 내려받았습니다.`, `${rows.length} conversations downloaded.`), btn); } },
          { id: "evConvExportJsonl", label: gcTx("목록 JSONL 내려받기", "Download the list as JSONL"), surface: "download", run: (btn) => { const rows = cvExport(cvShown()); safeExportJsonl(rows, "conversation-search-export.jsonl", gcTx(`대화 ${rows.length}건을 내려받았습니다.`, `${rows.length} conversations downloaded.`), btn); } },
        ]),
        tools: [
          gcSearch({ id: "evConvSearch", label: gcTx("대화 내용 검색", "Search the conversations"), placeholder: gcTx("질문과 답변에서 찾기", "Find in questions and answers"), value: cv.q, onInput: (q) => cvSeek({ q }) }),
          gcSelect({ id: "evConvMode", label: gcTx("검색 방식", "How to search"), value: cv.mode, options: [["terms", gcTx("모든 단어 포함", "All words")], ["phrase", gcTx("입력한 그대로", "Exact text")]], onChange: (mode) => cvSeek({ mode }) }),
        ],
        chips: () => {
          const rows = cvMatches();
          const count = (kind) => (rows ? rows.filter((r) => kind === "all" || r.kind === kind).length : undefined);
          return [parts.chips({ label: gcTx("종류", "Kind"), active: cv.kind, onChange: (kind) => { Object.assign(cv, { kind, page: 1 }); cvAddress(true); cv.list.refresh(); }, items: [{ key: "all", label: gcTx("전체", "All"), count: count("all") }, ...Object.entries(CV_KINDS).map(([key, name]) => ({ key, label: gcT(name), count: count(key) }))] })];
        },
        draw() {
          if (cv.found?.error) return { count: "", body: [parts.state("unavailable", { title: gcTx("검색하지 못했습니다", "The search failed"), text: gcTx("일치하는 대화가 없다는 뜻이 아닙니다.", "This does not mean that nothing matches."), onRetry: () => { cv.found = null; cvSearch(); cv.list.refresh(); } })] };
          if (!cvMatches()) return { count: "", body: [parts.loading(5)] };
          const rows = cvShown();
          cv.page = gcPageIn(cv.page, rows.length);
          if (!rows.length) {
            const filtered = cv.q.trim() || cv.kind !== "all";
            return { count: gcTx("0건", "0"), body: [filtered ? rcNothing(cv.kind === "sent" && !cv.q.trim() ? gcTx("다른 채널로 보낸 알림이 없습니다", "Nothing was sent to other channels") : gcTx("일치하는 대화가 없습니다", "No conversation matches"), cvReset) : parts.state("empty", { title: gcTx("저장된 대화가 없습니다", "No conversation is stored"), text: gcTx("AI 채팅에서 물어보면 여기에 쌓입니다.", "What you ask in the AI chat is kept here.") })] };
          }
          const table = gcTable({
            id: "evConvTable",
            label: gcTx("지난 대화 목록", "Past conversations"),
            columns: [gcTx("대화", "Conversation"), gcTx("종류", "Kind"), gcTx("주고받은 횟수", "Messages"), gcTx("마지막 시각", "Last")],
            rows: gcSlice(rows, cv.page).map((r) => ({
              id: r.id,
              open: (node) => cvOpen(r.id, node),
              cells: [
                gcNameCell(r.title, r.kind === "asked" ? r.start : r.channel),
                r.kind === "asked" ? gcT(CV_KINDS.asked) : parts.badge(gcT(CV_STATES[r.state]?.name) || gcT(CV_KINDS.sent), CV_STATES[r.state]?.tone || "neutral"),
                r.kind === "asked" ? gcTimes(r.turns) : "",
                gcEl("time", null, gcShort(r.at)),
              ],
            })),
          });
          cvMark(table);
          return { count: gcTx(`${gcNum(rows.length)}건`, gcNum(rows.length)), body: [table, gcPager(rows.length, cv.page, (p) => { cv.page = p; cv.list.refresh(); })] };
        },
        note: [
          st.data.sessions.length >= CV_LIMIT ? gcTx(`최근 ${CV_LIMIT}건까지 보입니다. 더 오래된 대화는 검색하면 나옵니다.`, `The latest ${CV_LIMIT} are listed. Search to find older ones.`) : "",
          gcTx("내가 나눈 대화만 보입니다.", "Only your own conversations are listed."),
          cv.sentError ? gcTx("FDAI가 보낸 알림은 읽지 못했습니다.", "The messages sent by FDAI could not be read.") : "",
        ].filter(Boolean).join(" "),
      });
      cv.list = list;
      host.replaceChildren(list.card);
    }
