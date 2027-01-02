// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

  /* Regular checks: questions that FDAI asks again at a set time. Each check is edited where it is read. */
  (() => {
    const API = "/api/v1/chat/checks";
    const VIEW = "/chat?view=checks";
    const page = document.getElementById("cdChecks");
    const opener = document.getElementById("cdChecksBtn");
    if (!page || !opener) return;
    const stage = page.parentElement;
    const list = document.getElementById("cdChecksList");
    const starters = document.getElementById("cdChecksStarters");
    const cards = new Map();
    let most = 10;
    let canSave = true;
    let timer = 0;
    let drafts = 0;

    const parts = () => window.FdaiParts;
    const t = (ko, en) => parts().tx(ko, en);
    const el = (tag, cls, ...kids) => {
      const node = document.createElement(tag);
      if (cls) node.className = cls;
      node.append(...kids.filter((kid) => kid !== null && kid !== undefined && kid !== ""));
      return node;
    };
    const isEnglish = () => t("ko", "en") === "en";

    const READY = [
      {
        name: ["아침 요약", "Morning summary"], cadence: "weekdays", at: "09:00", only_changes: false,
        question: ["지난 24시간 동안 새로 생긴 문제와 해결된 문제, 지금 승인을 기다리는 요청, 비용 변화를 요약해줘", "Summarize the last 24 hours: new problems, solved problems, requests that wait for an approval, and how the cost changed"],
        why: ["밤사이 일어난 일을 한 장으로", "What happened overnight, on one page"],
      },
      {
        name: ["만료 임박", "About to expire"], cadence: "weekly", at: "09:00", only_changes: true,
        question: ["30일 안에 만료되는 인증서와 비밀이 있어?", "Which certificates and secrets expire within 30 days?"],
        why: ["인증서와 비밀의 만료를 미리", "Certificates and secrets, before they expire"],
      },
      {
        name: ["백업 실패", "Failed backups"], cadence: "daily", at: "08:30", only_changes: true,
        question: ["지난 24시간 동안 실패한 백업이 있어?", "Did a backup fail in the last 24 hours?"],
        why: ["실패했을 때만 알림", "Tells you when something changed"],
      },
      {
        name: ["비용 변화", "Cost changes"], cadence: "weekly", at: "09:00", only_changes: false,
        question: ["지난주보다 이번 주 비용이 많이 늘어난 곳은 어디야?", "Where did the cost of this week grow most compared with last week?"],
        why: ["지난주보다 늘어난 곳", "What grew since last week"],
      },
      {
        name: ["외부 경고 조사", "Alert of another tool"], cadence: "called", at: "09:00", only_changes: false,
        question: ["첨부한 경고의 원인을 찾고, 영향받는 리소스와 먼저 할 일을 알려줘", "Find the cause of the attached alert, and tell me which resources are affected and what to do first"],
        why: ["다른 도구가 부르면 바로 조사", "Starts when another tool calls"],
      },
    ];
    const one = (pair) => t(pair[0], pair[1]);

    const CADENCES = () => [["hourly", t("매시간", "Hourly")], ["daily", t("매일", "Daily")], ["weekdays", t("평일", "Weekdays")], ["weekly", t("매주", "Weekly")], ["monthly", t("매월", "Monthly")], ["called", t("외부에서 부를 때", "When another system calls")]];
    const DAYS = () => [["1", t("월요일", "Monday")], ["2", t("화요일", "Tuesday")], ["3", t("수요일", "Wednesday")], ["4", t("목요일", "Thursday")], ["5", t("금요일", "Friday")], ["6", t("토요일", "Saturday")], ["0", t("일요일", "Sunday")]];
    const DATES = () => Array.from({ length: 28 }, (_, i) => [String(i + 1), t(`${i + 1}일`, `Day ${i + 1}`)]);
    const ZONES = { "Asia/Seoul": ["한국 시간", "Korea time"], UTC: ["UTC", "UTC"], "Asia/Tokyo": ["일본 시간", "Japan time"], "America/New_York": ["뉴욕 시간", "New York time"], "America/Los_Angeles": ["로스앤젤레스 시간", "Los Angeles time"], "Europe/London": ["런던 시간", "London time"] };

    const REASONS = {
      finished: ["정한 끝에 도달해 꺼졌습니다.", "It reached its end and is off."],
      no_access: ["만든 사람에게 FDAI를 볼 권한이 없어 꺼졌습니다.", "It is off, because its person may not use FDAI any more."],
      unseen: ["60일 동안 FDAI를 열지 않아 꺼졌습니다.", "It is off, because you did not open FDAI for 60 days."],
      no_model: ["AI 모델이 답하지 않았습니다.", "The AI model did not answer."],
      asks_for_a_change: ["질문이 조회가 아니라 작업 요청으로 읽혔습니다. 질문을 고쳐 주세요.", "The question reads as a request to do something. Please reword it."],
      time_limit: ["10분 안에 끝나지 않아 멈췄습니다.", "It was stopped after 10 minutes."],
      interrupted: ["FDAI가 다시 시작되어 끝나지 못했습니다.", "FDAI was restarted before it ended."],
    };
    const reasonText = (code) => one(REASONS[code] || ["채팅이 답하지 않았습니다.", "The chat did not answer."]);
    const ERRORS = {
      too_many_checks: ["더 만들 수 없습니다. 쓰지 않는 점검을 먼저 지워 주세요.", "No more checks can be added. Delete one that you do not need."],
      check_only_reads: ["정기 점검은 조회만 할 수 있습니다. 바꾸는 요청은 반복할 수 없습니다.", "A regular check only reads. A request for a change cannot be repeated."],
      end_in_the_past: ["끝나는 날이 이미 지났습니다.", "The last day is in the past."],
      invalid_end: ["끝나는 날을 골라 주세요.", "Choose the last day."],
      invalid_runs: ["횟수를 1에서 1000 사이로 적어 주세요.", "Enter a number of runs from 1 to 1000."],
      invalid_question: ["반복할 질문을 500자 안으로 적어 주세요.", "Write the question to repeat, up to 500 characters."],
      invalid_name: ["이름을 80자 안으로 적어 주세요.", "Write a name of up to 80 characters."],
      invalid_time: ["시각을 골라 주세요.", "Choose a time."],
      check_already_running: ["이미 실행 중입니다.", "It is already running."],
      check_not_found: ["이미 지워진 점검입니다.", "This check was already deleted."],
      no_signing_secret: ["이 설치에는 서명에 쓸 비밀값이 없어 외부에서 부를 수 없습니다. FDAI를 업데이트하면 만들어집니다.", "This installation has no secret to sign with, so nothing can call it. An update of FDAI creates it."],
      db_writes_disabled: ["이 콘솔은 저장이 꺼져 있습니다.", "Saving is switched off in this Console."],
    };
    const errorText = (status, code) => (ERRORS[code] ? one(ERRORS[code])
      : status === 401 ? t("로그인이 끝났습니다. 다시 로그인해 주세요.", "Your sign-in has ended. Please sign in again.")
        : status === 403 ? t("이 작업을 할 권한이 없습니다.", "You do not have permission for this.")
          : t("저장하지 못했습니다. 잠시 후 다시 시도해 주세요.", "It was not saved. Please try again in a moment."));

    async function send(method, path, body) {
      const res = await fetch(`${API}${path}`, {
        method, headers: { "content-type": "application/json", accept: "application/json" }, body: body ? JSON.stringify(body) : undefined,
      }).catch(() => null);
      const data = (res && await res.json().catch(() => null)) || {};
      if (!res || !res.ok) throw new Error(errorText(res ? res.status : 0, data.error));
      return data;
    }

    const RESULTS = { answered: ["답함", "Answered", "neutral"], first: ["첫 결과", "First result", "neutral"], changed: ["달라짐", "Changed", "sre"], same: ["그대로", "Same", "neutral"], failed: ["실패", "Failed", "critical"] };
    function resultBadge(run) {
      const [ko, en, tone] = RESULTS[run.status] || RESULTS.failed;
      return parts().badge(t(ko, en), tone);
    }
    const resultText = (run) => (run.status === "failed" ? reasonText(run.reason) : run.summary);

    function choice(options, value, label) {
      const select = el("select", "cs-select", ...options.map(([key, text]) => {
        const option = el("option", "", text);
        option.value = key;
        return option;
      }));
      select.value = value;
      select.setAttribute("aria-label", label);
      return select;
    }
    function input(type, value, label) {
      const node = el("input", "cs-input");
      node.type = type;
      node.value = value;
      node.setAttribute("aria-label", label);
      return node;
    }
    const labeled = (text, ...kids) => el("label", "rc-field", el("span", "", text), ...kids);

    /** One check with all its fields. `item.id` is empty for one that is not saved yet. */
    function makeCard(first) {
      let item = first;
      const isDraft = () => !item.id;
      const name = input("text", item.name, t("점검 이름", "Name of the check"));
      name.maxLength = 80;
      name.classList.add("rc-name");
      const question = el("textarea", "cs-input rc-question");
      question.rows = 2;
      question.maxLength = 500;
      question.setAttribute("aria-label", t("반복할 질문", "Question to repeat"));
      const cadence = choice(CADENCES(), item.cadence, t("주기", "How often"));
      const weekday = choice(DAYS(), String(item.weekday), t("요일", "Day of the week"));
      const date = choice(DATES(), String(item.day_of_month), t("날짜", "Day of the month"));
      const at = input("time", item.at, t("시각", "Time"));
      const minute = choice([0, 10, 15, 20, 30, 40, 45, 50].map((m) => [String(m), t(`${m}분`, `Minute ${m}`)]), "0", t("몇 분", "Minute"));
      const zone = el("small", "rc-zone", one(ZONES[item.timezone] || [item.timezone, item.timezone]));
      const tell = choice([["false", t("매번 알림", "Tell me every time")], ["true", t("달라졌을 때만 알림", "Tell me when it changed")]], "false", t("알림", "Notification"));
      const end = choice([["", t("계속", "No end")], ["date", t("날짜까지", "Until a day")], ["runs", t("횟수만큼", "Number of runs")]], "", t("끝", "End"));
      const until = input("date", "", t("마지막 날", "Last day"));
      const runs = input("number", "", t("실행 횟수", "Number of runs"));
      Object.assign(runs, { min: "1", max: "1000", step: "1", placeholder: "10" });
      const call = el("div", "rc-call");
      const error = el("p", "rc-error");
      error.setAttribute("role", "alert");
      const thumb = el("span", "cs-switch-thumb");
      thumb.setAttribute("aria-hidden", "true");
      const onoff = el("button", "cs-switch", thumb);
      onoff.type = "button";
      onoff.setAttribute("role", "switch");
      const status = el("div", "rc-status");
      const history = el("details", "rc-history");
      const save = parts().button({ label: isDraft() ? t("점검 만들기", "Create") : t("저장", "Save"), kind: "main", onClick: store });
      const undo = parts().button({ label: isDraft() ? t("그만두기", "Discard") : t("되돌리기", "Undo"), kind: "quiet", onClick: reset });
      const run = parts().button({ label: t("지금 실행", "Run now"), onClick: runNow });
      const remove = parts().button({ label: t("지우기", "Delete"), kind: "quiet", onClick: askRemove });
      const open = el("a", "cs-btn", t("결과 대화", "Results"));
      const sure = el("span", "rc-sure", t("이 점검을 지울까요? 지난 결과 대화는 남습니다.", "Delete this check? The conversation with its results stays."),
        parts().button({ label: t("지우기", "Delete"), kind: "danger", onClick: removeIt }),
        parts().button({ label: t("취소", "Cancel"), kind: "quiet", onClick: () => { sure.hidden = true; } }));
      sure.hidden = true;
      const changes = el("div", "rc-save", save, undo);
      const tellField = labeled(t("알림", "Notification"), tell);
      const card = el("article", "fp-card rc-card",
        el("div", "rc-head", onoff, name, el("div", "rc-actions", run, open, remove)),
        sure,
        question,
        el("div", "rc-fields",
          labeled(t("주기", "How often"), el("span", "rc-when", cadence, weekday, date, at, minute, zone)),
          tellField,
          labeled(t("끝", "End"), el("span", "rc-when", end, until, runs))),
        call, error, changes, status, history);

      function values() {
        const isHourly = cadence.value === "hourly";
        return {
          name: name.value.trim(), question: question.value.trim(), cadence: cadence.value, weekday: Number(weekday.value), day_of_month: Number(date.value),
          at: isHourly ? `00:${minute.value.padStart(2, "0")}` : at.value, only_changes: tell.value === "true" && cadence.value !== "called",
          until: end.value === "date" ? until.value || "-" : "", max_runs: end.value === "runs" ? Number(runs.value) || -1 : 0,
        };
      }
      const stored = () => Object.fromEntries(Object.keys(values()).map((key) => [key, item[key]]));
      const isDirty = () => isDraft() || JSON.stringify(values()) !== JSON.stringify(card.base);

      function fill() {
        name.value = item.name;
        question.value = item.question;
        cadence.value = item.cadence;
        weekday.value = String(item.weekday);
        date.value = String(item.day_of_month);
        at.value = item.at;
        const past = String(Number(item.at.slice(3)));
        if (![...minute.options].some((option) => option.value === past)) minute.append(new Option(t(`${past}분`, `Minute ${past}`), past));
        minute.value = past;
        tell.value = String(item.only_changes === true);
        end.value = item.until ? "date" : item.max_runs ? "runs" : "";
        until.value = item.until;
        runs.value = item.max_runs || "";
        card.base = values();
        error.textContent = "";
      }
      function show() {
        weekday.hidden = cadence.value !== "weekly";
        date.hidden = cadence.value !== "monthly";
        const isCalled = cadence.value === "called";
        at.hidden = isCalled || cadence.value === "hourly";
        minute.hidden = cadence.value !== "hourly";
        zone.hidden = at.hidden;
        tellField.hidden = isCalled;
        showCall(isCalled);
        until.hidden = end.value !== "date";
        runs.hidden = end.value !== "runs";
        changes.hidden = !isDirty();
        save.disabled = !canSave;
        card.classList.toggle("is-off", !isDraft() && !item.enabled);
        [onoff, run, open, remove, status, history].forEach((node) => { node.hidden = isDraft(); });
        if (isDraft()) return;
        onoff.setAttribute("aria-checked", String(item.enabled));
        onoff.setAttribute("aria-label", item.enabled ? t("켜짐. 누르면 끕니다", "On. Press to switch off") : t("꺼짐. 누르면 켭니다", "Off. Press to switch on"));
        run.disabled = item.running || !canSave;
        open.href = `/chat/sessions/${encodeURIComponent(item.session_id)}`;
        open.hidden = !item.runs.some((past) => past.status !== "failed");
        const [last, ...older] = item.runs;
        const when = (ms) => window.fdaiTime.short(ms);
        const next = item.running ? el("span", "rc-next is-running", t("실행 중입니다. 몇 분 걸릴 수 있습니다.", "It is running. This can take a few minutes."))
          : item.enabled && item.address ? el("span", "rc-next", t("부르기를 기다리는 중입니다. 하루 24번까지 실행합니다.", "It waits for a call. It runs up to 24 times a day."))
          : item.enabled ? el("span", "rc-next", t("다음 실행 ", "Next run "), el("b", "", when(item.next_run_ms)))
            : el("span", "rc-next", item.paused ? reasonText(item.paused) : t("꺼져 있습니다.", "It is off."));
        status.replaceChildren(next, last
          ? el("p", "rc-last", resultBadge(last), el("small", "", when(last.ended_ms || last.at_ms)), el("span", "", resultText(last)))
          : el("p", "rc-last", el("span", "", t("아직 실행한 적이 없습니다.", "It has not run yet."))));
        const wasOpen = history.open;
        history.replaceChildren(el("summary", "", t(`지난 결과 ${older.length}건`, `${older.length} earlier results`)),
          el("ul", "", ...older.map((past) => el("li", "", resultBadge(past), el("small", "", when(past.ended_ms || past.at_ms)), el("span", "", resultText(past), past.by_hand ? el("small", "", t(" · 직접 실행", " · by hand")) : "")))));
        history.open = wasOpen;
        history.hidden = older.length === 0;
      }
      /** The address and the key for the other system. The key is fetched only when somebody asks for it. */
      function showCall(isCalled) {
        call.hidden = !isCalled;
        const state = !isCalled ? "" : item.address ? `saved ${item.id}` : "draft";
        if (!isCalled || call.dataset.state === state) return;
        call.dataset.state = state;
        if (!item.address) {
          call.replaceChildren(el("p", "", t("저장하면 부를 주소와 서명 키가 나옵니다. 보낸 내용은 질문에 첨부한 파일처럼 쓰입니다.", "After saving you get the address and the signing key. What the system sends is used like an attached file.")));
          return;
        }
        const address = new URL(item.address, window.location.origin).href;
        const copy = (label, text, done) => parts().button({ label, onClick: async () => {
          try {
            await window.navigator.clipboard.writeText(await text());
            window.fdaiToast(done);
          } catch (err) { error.textContent = err instanceof DOMException ? t("복사하지 못했습니다. 직접 골라 복사해 주세요.", "It was not copied. Please select it and copy it yourself.") : err.message; }
        } });
        const keyOf = async (renew) => (await send("POST", `/${item.id}/key`, { renew })).key;
        const sample = [
          `body='{"title":"CPU 97%","resource":"vm-example"}'`,
          `sign=$(printf %s "$body" | openssl dgst -sha256 -hmac "$FDAI_KEY" | sed 's/^.* //')`,
          `curl -X POST '${address}' -H 'content-type: application/json' -H "x-hub-signature-256: sha256=$sign" -d "$body"`,
        ].join("\n");
        const code = el("pre", "", sample);
        code.tabIndex = 0;
        const sureKey = el("span", "rc-sure", t("새 키를 만들까요? 지금 키로 보내는 곳은 더 이상 부를 수 없습니다.", "Make a new key? Systems that use the present key can no longer call."),
          parts().button({ label: t("새 키 만들기", "New key"), kind: "danger", onClick: async () => {
            try {
              await keyOf(true);
              sureKey.hidden = true;
              window.fdaiToast(t("새 키를 만들었습니다. \"서명 키 복사\"로 가져가세요.", "The new key is ready. Use \"Copy the signing key\"."));
            } catch (err) { error.textContent = err.message; }
          } }),
          parts().button({ label: t("취소", "Cancel"), kind: "quiet", onClick: () => { sureKey.hidden = true; } }));
        sureKey.hidden = true;
        const where = input("text", address, t("부를 주소", "Address to call"));
        where.readOnly = true;
        where.addEventListener("focus", () => where.select());
        call.replaceChildren(
          labeled(t("부를 주소 (POST)", "Address to call (POST)"), where),
          el("div", "rc-call-acts",
            copy(t("주소 복사", "Copy the address"), () => address, t("주소를 복사했습니다.", "The address was copied.")),
            copy(t("서명 키 복사", "Copy the signing key"), () => keyOf(false), t("서명 키를 복사했습니다. 보내는 쪽의 비밀 값 칸에 넣으세요.", "The signing key was copied. Put it into the secret field of the sender.")),
            parts().button({ label: t("새 키로 바꾸기", "Change the key"), kind: "quiet", onClick: () => { sureKey.hidden = false; sureKey.querySelector("button").focus(); } })),
          sureKey,
          el("details", "rc-history", el("summary", "", t("연결하는 방법", "How to connect")),
            el("p", "", t("GitHub 웹훅과 Grafana 알림은 주소와 키만 넣으면 됩니다. 다른 도구는 아래처럼 본문에 서명해 보냅니다. Standard Webhooks 서명도 받습니다.", "A GitHub webhook and a Grafana alert only need the address and the key. Other tools sign the body as shown. Standard Webhooks signatures work too.")),
            code,
            copy(t("예시 복사", "Copy the example"), () => sample, t("예시를 복사했습니다.", "The example was copied.")),
            el("p", "", t("부른 쪽은 답을 받지 않습니다. 답은 이 점검의 대화와 알림함에 남습니다. 이 콘솔 주소에 닿을 수 있는 곳에서만 부를 수 있습니다.", "The caller gets no answer. It stays in the conversation of this check and in your inbox. The caller has to be able to reach this Console."))));
      }
      function accept(next) {
        item = next;
        fill();
        show();
      }

      async function store() {
        error.textContent = "";
        const body = values();
        if (!body.question) { error.textContent = one(ERRORS.invalid_question); question.focus(); return; }
        if (!body.name) delete body.name;
        try {
          const draft = isDraft();
          const saved = await send(draft ? "POST" : "PATCH", draft ? "" : `/${item.id}`, draft ? { ...body, lang: isEnglish() ? "en" : "ko" } : body);
          if (draft) {
            cards.delete(card.key);
            card.remove();
            await read();
            cards.get(saved.item.id)?.node.scrollIntoView({ block: "nearest" });
          } else accept(saved.item);
          window.fdaiToast(draft ? t("정기 점검을 만들었습니다.", "The regular check was created.") : t("저장했습니다.", "Saved."));
        } catch (err) { error.textContent = err.message; }
      }
      function reset() {
        if (!isDraft()) return accept(item);
        cards.delete(card.key);
        card.remove();
        drawStarters();
      }
      async function runNow() {
        error.textContent = "";
        try {
          await send("POST", `/${item.id}/run`);
          item = { ...item, running: true };
          show();
          again();
        } catch (err) { error.textContent = err.message; }
      }
      function askRemove() { sure.hidden = false; sure.querySelector("button").focus(); }
      async function removeIt() {
        try {
          await send("DELETE", `/${item.id}`);
          cards.delete(item.id);
          card.remove();
          drawStarters();
          window.fdaiToast(t("정기 점검을 지웠습니다.", "The regular check was deleted."));
        } catch (err) { error.textContent = err.message; }
      }
      onoff.addEventListener("click", async () => {
        error.textContent = "";
        onoff.disabled = true;
        try {
          const saved = await send("PATCH", `/${item.id}`, { enabled: !item.enabled });
          const typed = isDirty();
          item = saved.item;
          if (!typed) fill();
          show();
        } catch (err) { error.textContent = err.message; }
        onoff.disabled = false;
      });
      card.addEventListener("input", () => { error.textContent = ""; show(); });
      fill();
      show();
      return {
        node: card, isDirty,
        /** What the server says now. What the person is typing stays. */
        update: (next) => {
          const typed = isDirty();
          item = next;
          if (!typed) fill();
          show();
        },
        isRunning: () => item.running === true,
        name: () => item.name,
        draw: show,
        focus: () => (item.question ? save : question).focus(),
      };
    }

    function addDraft(ready) {
      const open = [...cards.entries()].find(([key]) => key.startsWith("draft"));
      if (open) { open[1].node.remove(); cards.delete(open[0]); }
      const key = `draft-${drafts += 1}`;
      const card = makeCard({
        id: "", name: ready ? one(ready.name) : "", question: ready ? one(ready.question) : "", cadence: ready ? ready.cadence : "daily", weekday: 1, day_of_month: 1,
        at: ready ? ready.at : "09:00", timezone: "Asia/Seoul", only_changes: ready ? ready.only_changes : false, until: "", max_runs: 0, enabled: true, runs: [],
      });
      card.node.key = key;
      card.node.classList.add("is-draft");
      cards.set(key, card);
      list.querySelector(".fp-state, .fp-loading")?.remove();
      list.prepend(card.node);
      drawStarters();
      card.focus();
      card.node.scrollIntoView({ block: "nearest" });
    }

    function drawStarters() {
      const taken = new Set([...cards.values()].map((card) => card.name()));
      const saved = [...cards.keys()].filter((key) => !key.startsWith("draft")).length;
      const isFull = saved >= most;
      const tile = (title, text, onClick) => {
        const node = el("button", "rc-starter", el("b", "", title), el("span", "", text));
        node.type = "button";
        node.disabled = isFull || !canSave;
        node.addEventListener("click", onClick);
        return node;
      };
      starters.replaceChildren(
        tile(t("직접 쓰기", "Write your own"), t("원하는 질문을 정한 시각마다", "Any question, at a time you choose"), () => addDraft(null)),
        ...READY.filter((ready) => !taken.has(one(ready.name))).map((ready) => tile(one(ready.name), one(ready.why), () => addDraft(ready))));
      const note = document.getElementById("cdChecksNote");
      note.textContent = !canSave ? one(ERRORS.db_writes_disabled) : isFull ? t(`한 사람이 ${most}개까지 만들 수 있습니다.`, `One person can have up to ${most} checks.`) : "";
      note.hidden = !note.textContent;
      opener.querySelector("small").textContent = saved ? String(saved) : "";
    }

    function again() {
      window.clearTimeout(timer);
      if (page.hidden) return;
      const isBusy = [...cards.values()].some((card) => card.isRunning());
      timer = window.setTimeout(() => { if (document.hidden) again(); else read(); }, isBusy ? 5000 : 60000);
    }

    async function read() {
      try {
        const got = await parts().fetchJson(API);
        most = got.most;
        canSave = got.can_save === true;
        list.querySelectorAll(".fp-state, .fp-loading").forEach((node) => node.remove());
        const known = new Set(got.items.map((item) => item.id));
        [...cards.entries()].forEach(([key, card]) => {
          if (key.startsWith("draft") || known.has(key)) return;
          card.node.remove();
          cards.delete(key);
        });
        got.items.forEach((item) => {
          if (cards.has(item.id)) return cards.get(item.id).update(item);
          const card = makeCard(item);
          cards.set(item.id, card);
          const before = [...list.children].find((node) => node.dataset.created && Number(node.dataset.created) < got.items.length - got.items.indexOf(item));
          card.node.dataset.created = String(got.items.length - got.items.indexOf(item));
          list.insertBefore(card.node, before || null);
        });
        if (!cards.size) list.append(parts().state("empty", { title: t("아직 정기 점검이 없습니다", "No regular check yet"), text: t("위에서 하나를 고르거나, 채팅에 \"평일 아침 9시마다 새 경고를 알려줘\"처럼 적어 보세요.", "Choose one above, or write in the chat: \"Every weekday at 9, tell me the new alerts\".") }));
      } catch (err) {
        list.querySelectorAll(".fp-state, .fp-loading").forEach((node) => node.remove());
        list.prepend(parts().failure(err, read));
      }
      drawStarters();
      again();
    }

    function openView(push) {
      if (!page.hidden) return;
      // Only one view stands over the conversation.
      window.dispatchEvent(new CustomEvent("fdai:chat-view", { detail: "checks" }));
      page.hidden = false;
      stage.classList.add("is-checks");
      opener.setAttribute("aria-current", "page");
      document.getElementById("cdWorkspace").classList.remove("left-open-mobile");
      document.getElementById("cdMobileScrim").hidden = true;
      if (push) window.history.pushState({ checks: true }, "", VIEW);
      if (!cards.size) list.replaceChildren(parts().loading(3));
      read();
      document.getElementById("cdChecksTitle").focus({ preventScroll: true });
    }
    function hideView() {
      if (page.hidden) return;
      page.hidden = true;
      stage.classList.remove("is-checks");
      opener.removeAttribute("aria-current");
      window.clearTimeout(timer);
    }
    function closeView() {
      if (page.hidden) return;
      hideView();
      if (new URLSearchParams(window.location.search).get("view") === "checks") window.history.replaceState(null, "", "/chat");
    }

    window.addEventListener("fdai:chat-carried", () => { if (!page.hidden) read(); });
    window.addEventListener("fdai:chat-view", (ev) => { if (ev.detail !== "checks") hideView(); });
    window.addEventListener("beforeunload", (ev) => {
      if ([...cards.values()].some((card) => card.isDirty())) ev.preventDefault();
    });
    document.addEventListener("DOMContentLoaded", () => {
      const say = (node, ko, en) => { node.textContent = t(ko, en); };
      say(opener.querySelector("span"), "정기 점검", "Regular checks");
      say(document.getElementById("cdChecksTitle"), "정기 점검", "Regular checks");
      say(document.getElementById("cdChecksBack"), "대화로 돌아가기", "Back to the chat");
      say(page.querySelector(".rc-lead"), "정한 시각마다 질문을 다시 실행해 한 대화에 모으고 알림함으로 알립니다. 조회만 합니다.", "FDAI asks the question again at the set time, keeps the answers in one conversation and tells you in the inbox. It only reads.");
      starters.setAttribute("aria-label", t("새 점검", "New check"));
      opener.addEventListener("click", () => openView(true));
      document.getElementById("cdChecksBack").addEventListener("click", closeView);
      // A conversation that the person picks, or a new one, takes the place of this view.
      document.getElementById("cdSessionList").addEventListener("click", closeView);
      document.getElementById("cdNewChatBtn").addEventListener("click", closeView);
      window.addEventListener("popstate", () => {
        if (new URLSearchParams(window.location.search).get("view") === "checks") openView(false); else closeView();
      });
      drawStarters();
      if (new URLSearchParams(window.location.search).get("view") === "checks") openView(false);
    });
  })();
