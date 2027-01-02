// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

  /* Team procedures: how the team works a kind of fault. FDAI follows one when a question or an incident fits.
     Each is edited where it is read, and the incidents of the last days show at once what it would catch. */
  (() => {
    const API = "/api/v1/chat/procedures";
    const VIEW = "/chat?view=procedures";
    const page = document.getElementById("cdProcedures");
    const opener = document.getElementById("cdProceduresBtn");
    if (!page || !opener) return;
    const stage = page.parentElement;
    const list = document.getElementById("cdProceduresList");
    const note = document.getElementById("cdProceduresNote");
    const starters = document.getElementById("cdProceduresStarters");
    const cards = new Map();
    let most = 30;
    let canSave = true;
    let studiesOn = true;
    let drafts = 0;

    const parts = () => window.FdaiParts;
    const t = (ko, en) => parts().tx(ko, en);
    const one = (pair) => t(pair[0], pair[1]);
    const el = (tag, cls, ...kids) => {
      const node = document.createElement(tag);
      if (cls) node.className = cls;
      node.append(...kids.filter((kid) => kid !== null && kid !== undefined && kid !== ""));
      return node;
    };
    const SEVERITIES = [["critical", "긴급", "Critical"], ["high", "높음", "High"], ["medium", "보통", "Medium"], ["low", "낮음", "Low"]];
    const severityName = (key) => { const found = SEVERITIES.find(([known]) => known === key); return found ? t(found[1], found[2]) : key; };

    const READY = [
      {
        name: ["느린 응답", "Slow responses"], words: [["느림", "느려", "지연", "timeout"], ["slow", "latency", "timeout"]], why: ["가장 깊은 곳의 원인부터", "From the deepest cause up"],
        steps: [
          "1. 최근 3시간의 서비스 호출을 보고 가장 깊은 곳에서 느린 서비스를 찾는다.\n2. 그 서비스가 데이터베이스를 쓰면 느린 쿼리와 대기 원인을 본다.\n3. 같은 시각의 배포와 설정 변경을 확인한다.\n4. CPU, 메모리, 복제본 수가 한도에 닿았는지 본다.\n5. 원인 하나를 정하고, 되돌리는 방법과 확인 방법을 함께 제안한다.",
          "1. Read the calls between services of the last 3 hours and find the deepest slow one.\n2. If it uses a database, read its slow queries and what they waited for.\n3. Check releases and changed settings at the same time.\n4. See whether CPU, memory or the number of replicas reached a limit.\n5. Name one cause, with the way back and how to check it.",
        ],
      },
      {
        name: ["5xx 오류", "5xx errors"], words: [["5xx", "500", "502", "503", "오류"], ["5xx", "500", "502", "503", "error"]], why: ["배포, 서버, 연결된 서비스 순서로", "Release, servers, then dependencies"],
        steps: [
          "1. 오류가 시작된 시각과 그 직전에 나간 배포를 비교한다.\n2. 게이트웨이나 부하 분산기 뒤의 서버가 상태 검사에 실패하는지 본다.\n3. 애플리케이션 오류 로그를 메시지별로 묶어 가장 많은 것을 본다.\n4. 연결된 서비스의 실패를 확인한다.\n5. 배포가 원인이면 이전 버전으로 돌아가는 명령을 제안한다.",
          "1. Compare the time of the first errors with the last release before it.\n2. See whether the servers behind the gateway or load balancer fail their probe.\n3. Group the error logs of the application by message and look at the largest group.\n4. Check failures of the services behind it.\n5. When the release is the cause, propose the command that goes back to the version before.",
        ],
      },
      {
        name: ["디스크 부족", "Disk is full"], words: [["디스크", "disk"], ["disk", "storage full"]], why: ["무엇이 채웠는지와 늘리는 방법", "What filled it and how to grow it"],
        steps: [
          "1. 디스크 사용량이 언제부터 늘었는지 본다.\n2. 같은 때 늘어난 로그, 백업, 데이터를 찾는다.\n3. 지금 속도로 언제 가득 차는지 계산한다.\n4. 지워도 되는 것은 담당자에게 확인하도록 안내하고, 늘리는 명령과 비용을 제안한다.",
          "1. See since when the use of the disk grows.\n2. Look for logs, backups or data that grew at the same time.\n3. Work out when it is full at this pace.\n4. Ask the owner about what may be deleted, and propose the command to grow the disk with its cost.",
        ],
      },
    ];

    const ERRORS = {
      name_taken: ["같은 이름의 절차가 있습니다. 다른 이름을 적어 주세요.", "Another procedure has this name. Write a different one."],
      too_many_procedures: ["더 저장할 수 없습니다. 쓰지 않는 절차를 먼저 지워 주세요.", "No more procedures can be saved. Delete one that you do not need."],
      invalid_name: ["이름을 80자 안으로 적어 주세요.", "Write a name of up to 80 characters."],
      invalid_steps: ["절차를 3000자 안으로 적어 주세요.", "Write the steps in up to 3000 characters."],
      invalid_words: ["단어는 두 글자 이상으로 10개까지 쓸 수 있습니다.", "Write up to 10 words of two letters or more."],
      invalid_resources: ["리소스 이름은 10개까지 쓸 수 있습니다. 예: web-*, pg-orders", "Write up to 10 resource names, for example web-*, pg-orders."],
      invalid_severities: ["어느 심각도에서 시작할지 하나 이상 골라 주세요.", "Choose at least one severity."],
      fits_everything: ["인시던트에서 시작하려면 단어나 리소스 이름이 필요합니다.", "To begin with an incident, it needs a word or a resource name."],
      invalid_question: ["시험할 질문을 1000자 안으로 적어 주세요.", "Write a question of up to 1000 characters for the trial."],
      trial_running: ["다른 시험이 진행 중입니다. 끝난 뒤 다시 눌러 주세요.", "Another trial is running. Try again when it has ended."],
      trial_not_found: ["시험 결과를 찾지 못했습니다. 다시 시험해 주세요.", "The result of the trial was not found. Please try again."],
      no_model: ["AI 모델이 답하지 않았습니다.", "The AI model did not answer."],
      asks_for_a_change: ["질문이 조회가 아니라 작업 요청으로 읽혔습니다. 질문을 고쳐 주세요.", "The question reads as a request to do something. Please reword it."],
      time_limit: ["20분 안에 끝나지 않아 멈췄습니다.", "It was stopped after 20 minutes."],
      procedure_not_found: ["이미 지워진 절차입니다.", "This procedure was already deleted."],
      db_writes_disabled: ["이 콘솔은 저장이 꺼져 있습니다.", "Saving is switched off in this Console."],
    };
    const errorText = (status, code) => (ERRORS[code] ? one(ERRORS[code])
      : status === 401 ? t("로그인이 끝났습니다. 다시 로그인해 주세요.", "Your sign-in has ended. Please sign in again.")
        : status === 403 ? t("이 작업을 할 권한이 없습니다.", "You do not have permission for this.")
          : t("처리하지 못했습니다. 잠시 후 다시 시도해 주세요.", "That did not work. Please try again in a moment."));

    async function send(method, path, body) {
      const res = await fetch(`${API}${path}`, {
        method, headers: { "content-type": "application/json", accept: "application/json" }, body: body ? JSON.stringify(body) : undefined,
      }).catch(() => null);
      const data = (res && await res.json().catch(() => null)) || {};
      if (!res || !res.ok) throw new Error(errorText(res ? res.status : 0, data.error));
      return data;
    }

    function field(tag, label, most) {
      const node = el(tag, "cs-input");
      if (tag === "input") node.type = "text";
      node.maxLength = most;
      node.setAttribute("aria-label", label);
      return node;
    }
    const labeled = (text, ...kids) => el("label", "rc-field", el("span", "", text), ...kids);
    const apart = (text) => text.split(",").map((part) => part.trim()).filter(Boolean);
    const isSame = (a, b) => JSON.stringify(a) === JSON.stringify(b);

    /** One procedure with all its fields. `item.id` is empty for one that is not saved yet. */
    function makeCard(first, key) {
      let item = first;
      let asked = 0;
      const isDraft = () => !item.id;
      const name = field("input", t("절차 이름", "Name of the procedure"), 80);
      name.classList.add("rc-name");
      name.placeholder = t("예: 결제 지연 대응", "For example: slow payments");
      const words = field("input", t("질문이나 인시던트에 있는 단어", "Words in the question or incident"), 800);
      words.placeholder = t("예: 결제, 지연, timeout", "For example: payment, slow, timeout");
      const resources = field("input", t("리소스 이름", "Resource names"), 800);
      resources.placeholder = t("예: web-*, pg-orders", "For example: web-*, pg-orders");
      resources.setAttribute("spellcheck", "false");
      const steps = field("textarea", t("절차", "Steps"), 3000);
      steps.classList.add("rc-question");
      steps.rows = 7;
      steps.placeholder = t("1. 먼저 볼 것\n2. 다음에 볼 것\n3. 원인별로 제안할 것", "1. What to look at first\n2. What to look at next\n3. What to propose for each cause");
      const onoff = el("button", "cs-switch", el("span", "cs-switch-thumb"));
      onoff.type = "button";
      onoff.setAttribute("role", "switch");
      onoff.addEventListener("click", () => toggle());
      const begins = el("input");
      begins.type = "checkbox";
      const boxes = SEVERITIES.map(([value, ko, en]) => {
        const box = el("input");
        box.type = "checkbox";
        box.value = value;
        return [box, el("label", "pr-box", box, el("span", "", t(ko, en)))];
      });
      const severities = el("span", "pr-boxes", ...boxes.map(([, label]) => label));
      severities.setAttribute("role", "group");
      severities.setAttribute("aria-label", t("심각도", "Severity"));
      const studies = el("p", "sq-hint", t("원인 분석 화면에서 자동 조사를 켜야 시작합니다.", "It begins only while automatic studies are on in the root cause screen."));
      const past = el("details", "rc-history pr-past", el("summary", ""), el("div", "pr-past-body"));
      const trial = makeTrial(() => ({ ...values(), id: item.id }), () => isDraft() || steps.value.trim() === item.steps);
      const error = el("p", "rc-error");
      error.setAttribute("role", "alert");
      const hint = el("p", "sq-hint");
      const save = parts().button({ label: isDraft() ? t("절차 저장", "Save the procedure") : t("저장", "Save"), kind: "main", onClick: store });
      const undo = parts().button({ label: isDraft() ? t("그만두기", "Discard") : t("되돌리기", "Undo"), kind: "quiet", onClick: reset });
      const remove = parts().button({ label: t("지우기", "Delete"), kind: "quiet", onClick: () => { sure.hidden = false; sure.querySelector("button").focus(); } });
      const sure = el("span", "rc-sure", t("이 절차를 지울까요? 모든 사용자에게서 사라집니다.", "Delete this procedure? It is gone for everyone."),
        parts().button({ label: t("지우기", "Delete"), kind: "danger", onClick: removeIt }),
        parts().button({ label: t("취소", "Cancel"), kind: "quiet", onClick: () => { sure.hidden = true; } }));
      sure.hidden = true;
      const changes = el("div", "rc-save", save, undo);
      const card = el("article", "fp-card rc-card",
        el("div", "rc-head", onoff, name, el("div", "rc-actions", remove)), sure,
        el("div", "rc-fields pr-fields", labeled(t("질문이나 인시던트에 있는 단어 (하나라도)", "Words in the question or incident (any of them)"), words), labeled(t("리소스 이름 (*는 아무 글자)", "Resource names (* is any letters)"), resources)),
        labeled(t("절차", "Steps"), steps),
        el("div", "pr-begins", el("label", "pr-box", begins, el("span", "", t("맞는 인시던트가 생기면 FDAI가 먼저 조사", "FDAI looks first when a matching incident opens"))), severities), studies,
        past, trial.node, hint, error, changes);

      const chosen = () => boxes.filter(([box]) => box.checked).map(([box]) => box.value);
      const values = () => ({ name: name.value.trim(), words: apart(words.value), resources: apart(resources.value), steps: steps.value.trim(), incidents: begins.checked, severities: chosen() });
      const isDirty = () => isDraft() || Object.entries(values()).some(([field, value]) => !isSame(value, item[field]));
      function fill() {
        name.value = item.name;
        words.value = item.words.join(", ");
        resources.value = item.resources.join(", ");
        steps.value = item.steps;
        begins.checked = item.incidents;
        boxes.forEach(([box]) => { box.checked = item.severities.includes(box.value); });
      }
      function show() {
        const now = values(), isOpen = !now.words.length && !now.resources.length;
        hint.textContent = !isOpen ? "" : t("단어와 리소스 이름이 비어 있으면 질문에서 절차 이름을 말할 때만 씁니다.", "Without words and resource names it is used only when a question says its name.");
        hint.hidden = !isOpen;
        changes.hidden = !isDirty();
        remove.hidden = onoff.hidden = isDraft();
        onoff.setAttribute("aria-checked", String(item.on === true));
        onoff.setAttribute("aria-label", t("이 절차 사용", "Use this procedure"));
        card.classList.toggle("is-off", !isDraft() && !item.on);
        severities.hidden = !begins.checked;
        studies.hidden = !begins.checked || studiesOn;
        save.disabled = remove.disabled = onoff.disabled = !canSave;
        past.hidden = isOpen;
        trial.say();
        past.firstChild.textContent = t("지난 30일 인시던트로 확인", "Check with the incidents of the last 30 days");
      }

      /** What these fields would have caught. An older answer never replaces a newer one. */
      async function readPast() {
        if (!past.open || past.hidden) return;
        const turn = ++asked, body = past.lastChild, now = values();
        if (!body.childElementCount) body.replaceChildren(parts().loading(2));
        let got = null, failed = "";
        // Without a chosen severity every incident counts, so the words can be judged alone.
        try { got = await send("POST", "/past-incidents", { words: now.words, resources: now.resources, severities: begins.checked && now.severities.length ? now.severities : SEVERITIES.map(([known]) => known) }); } catch (err) { failed = err.message; }
        if (turn !== asked) return;
        if (!got) { body.replaceChildren(el("p", "rc-error", failed)); return; }
        const rows = got.items.map((found) => {
          const title = el("strong", "", found.title || found.number);
          title.setAttribute("data-i18n-skip", "");
          const about = el("small", "", [severityName(found.severity), found.resource, window.fdaiTime.short(found.opened_at)].filter(Boolean).join(" · "));
          const test = parts().button({ label: t("시험 질문 만들기", "Make a test question"), onClick: () => tryWith(found) });
          return el("li", "", el("span", "pr-past-what", title, about), test);
        });
        const said = !got.looked_at ? t("지난 30일에 인시던트 기록이 없습니다.", "No incident was recorded in the last 30 days.")
          : t(`인시던트 ${got.looked_at}건 중 ${got.count}건이 맞습니다.`, `${got.count} of ${got.looked_at} incidents match.`)
            + (got.count > rows.length ? ` ${t(`최근 ${rows.length}건만 보입니다.`, `The newest ${rows.length} are shown.`)}` : "");
        body.replaceChildren(el("p", "sq-hint", said), rows.length ? el("ul", "", ...rows) : "");
      }
      let waiting = 0;
      const readSoon = () => { window.clearTimeout(waiting); waiting = window.setTimeout(readPast, 500); };

      function gone() {
        cards.delete(key);
        card.remove();
        drawState();
      }
      function reset() {
        error.textContent = "";
        if (isDraft()) return gone();
        fill();
        show();
        readSoon();
      }
      async function store() {
        error.textContent = "";
        save.disabled = true;
        try {
          const saved = await send(isDraft() ? "POST" : "PATCH", isDraft() ? "" : `/${item.id}`, values());
          if (isDraft()) {
            const isOpen = past.open;
            cards.delete(key);
            const next = addCard(saved.item);
            card.replaceWith(next.node);
            if (isOpen) next.node.querySelector(".pr-past").open = true;
          } else {
            item = saved.item;
            fill();
            readSoon();
          }
          window.fdaiToast(t("절차를 저장했습니다. 이제 맞는 질문에서 FDAI가 따릅니다.", "The procedure was saved. FDAI now follows it for matching questions."));
        } catch (err) { error.textContent = err.message; }
        show();
        drawState();
      }
      async function toggle() {
        error.textContent = "";
        try {
          item = { ...item, on: (await send("PATCH", `/${item.id}`, { on: !item.on })).item.on };
          window.fdaiToast(item.on ? t("절차를 켰습니다.", "The procedure is on.") : t("절차를 껐습니다.", "The procedure is off."));
        } catch (err) { error.textContent = err.message; }
        show();
      }
      async function removeIt() {
        try {
          await send("DELETE", `/${item.id}`);
          gone();
          window.fdaiToast(t("절차를 지웠습니다.", "The procedure was deleted."));
        } catch (err) { error.textContent = err.message; }
      }
      /** The person reads the question once more and begins. It does not name the procedure, as people ask. */
      function tryWith(found) {
        const title = found.title.replace(/["\n\r]/g, " ").replace(/\s+/g, " ").trim(), when = window.fdaiTime.exact(found.opened_at);
        trial.fill(t(`이 인시던트의 원인을 조사해줘. 리소스 ${found.resource}, 제목 "${title}", 발생 시각 ${when}`,
          `Find the cause of this incident. Resource ${found.resource}, title "${title}", opened at ${when}`));
      }
      card.addEventListener("input", () => { error.textContent = ""; show(); readSoon(); });
      begins.addEventListener("change", () => { if (begins.checked && !chosen().length) boxes.slice(0, 2).forEach(([box]) => { box.checked = true; }); show(); });
      past.addEventListener("toggle", readPast);
      fill();
      show();
      return { node: card, isDirty, isDraft, focus: () => name.focus(), update: (next) => { if (isDirty()) return; item = next; fill(); show(); }, show };
    }

    /** One question, answered without the change and with it, and a score of both for every step. */
    const ALWAYS = [["원인을 하나로 짚었나 (없으면 없다고)", "Names one cause, or says there is none"], ["측정값이나 기록으로 뒷받침했나", "Backed by a value or a record"], ["바로 할 일을 말했나", "Says what to do next"], ["확인하지 못한 것을 말했나", "Says what was not checked"]];
    const SHOWN = { fully: ["했음", "Done"], partly: ["일부만", "In part"], no: ["없음", "Missing"] };
    const AT = { before: ["첫 번째 답을 만드는 중", "Writing the first answer"], after: ["두 번째 답을 만드는 중", "Writing the second answer"], score: ["두 답을 채점하는 중", "Scoring both answers"] };
    const wait = (ms) => new Promise((done) => { window.setTimeout(done, ms); });

    function makeTrial(fields, hasSavedSteps) {
      const question = field("textarea", t("시험할 질문", "Question for the trial"), 1000);
      question.classList.add("rc-question");
      question.placeholder = t("예: web-shop 응답이 느린 원인을 찾아줘", "For example: why does web-shop answer slowly?");
      const begin = parts().button({ label: t("시험하기", "Try it"), onClick: run });
      const what = el("p", "sq-hint"), error = el("p", "rc-error"), result = el("div", "pr-trial-result");
      error.setAttribute("role", "alert");
      result.setAttribute("aria-live", "polite");
      const node = el("details", "rc-history pr-trial", el("summary", "", t("질문으로 시험하고 점수 보기", "Try a question and see the score")),
        el("div", "pr-past-body", what, question, el("div", "rc-actions", begin), error, result));
      const say = () => {
        what.textContent = `${hasSavedSteps() ? t("같은 질문을 이 절차 없이 한 번, 이 절차로 한 번 묻습니다.", "The same question is asked once without this procedure and once with it.")
          : t("같은 질문을 저장된 절차로 한 번, 고친 절차로 한 번 묻습니다.", "The same question is asked once with the saved procedure and once with the changed one.")} ${t("몇 분 걸리고 AI 사용량이 듭니다. 절차는 저장되지 않습니다.", "It takes a few minutes and uses AI. The procedure is not saved by it.")}`;
      };
      node.addEventListener("toggle", say);
      // The question is no part of the procedure.
      question.addEventListener("input", (ev) => { ev.stopPropagation(); error.textContent = ""; });
      begin.disabled = !canSave;

      async function run() {
        error.textContent = "";
        say();
        if (question.value.trim().length < 4) { error.textContent = one(ERRORS.invalid_question); question.focus(); return; }
        begin.disabled = true;
        try {
          result.replaceChildren(el("p", "sq-hint", one(AT.before)), parts().loading(3));
          const begun = await send("POST", "/trials", { ...fields(), question: question.value.trim(), lang: t("ko", "en") });
          for (let failures = 0; ;) {
            let state = null;
            try { state = await send("GET", `/trials/${begun.trial}`); failures = 0; } catch (err) { failures += 1; if (failures > 4) throw err; }
            if (state?.status === "failed") throw new Error(errorText(0, state.reason));
            if (state?.status === "done") { draw(state); break; }
            if (state) result.replaceChildren(el("p", "sq-hint", one(AT[state.at] || AT.before)), parts().loading(3));
            await wait(3000);
          }
        } catch (err) { result.replaceChildren(); error.textContent = err.message; }
        begin.disabled = !canSave;
      }

      function draw(state) {
        const names = [state.against === "saved" ? t("저장된 절차", "Saved procedure") : t("절차 없이", "Without the procedure"), state.against === "saved" ? t("고친 절차", "Changed procedure") : t("이 절차로", "With this procedure")];
        const score = state.score, kids = [];
        if (score) {
          const gain = score.after - score.before;
          kids.push(el("p", "pr-verdict", el("b", "", gain > 0 ? t(`${gain}점 좋아졌습니다.`, `Better by ${gain} points.`) : gain < 0 ? t(`${-gain}점 나빠졌습니다.`, `Worse by ${-gain} points.`) : t("점수가 같습니다.", "The score is the same.")),
            ` ${names[0]} ${score.before}, ${names[1].charAt(0).toLowerCase()}${names[1].slice(1)} ${score.after} ${t("(100점 만점)", "(of 100)")}`));
          const cell = (key) => el("td", "", parts().badge(one(SHOWN[key] || SHOWN.no), key === "fully" ? "live" : key === "partly" ? "human" : "neutral"));
          const rows = score.points.map(([before, after], at) => {
            const label = el("th", "", score.steps[at] ?? one(ALWAYS[at - score.steps.length]));
            label.scope = "row";
            if (at < score.steps.length) label.setAttribute("data-i18n-skip", "");
            return el("tr", "", label, cell(before), cell(after));
          });
          const heads = [t("항목", "Point"), ...names].map((name) => { const head = el("th", "", name); head.scope = "col"; return head; });
          kids.push(el("table", "pr-scores", el("thead", "", el("tr", "", ...heads)), el("tbody", "", ...rows)));
        } else kids.push(el("p", "sq-hint", t("점수를 매기지 못했습니다. 두 답을 직접 비교해 주세요.", "The answers could not be scored. Please compare them yourself.")));
        if (!state.fits) kids.push(el("p", "sq-hint", t("이 질문에는 단어나 리소스 이름이 맞지 않아, 실제로는 절차 이름을 말해야 쓰입니다.", "The words and resource names do not match this question, so it is really used only when its name is said.")));
        const answers = [state.before, state.after].map((text, at) => {
          const body = el("div", "agent-prose chat-md ed-prose");
          body.setAttribute("data-i18n-skip", "");
          window.fdaiChatEngine.renderMarkdownToNode(body, text || "", { streaming: false });
          const fold = el("details", "", el("summary", "", t(`답 보기: ${names[at]}`, `Answer: ${names[at]}`)), body);
          fold.open = !score;
          return fold;
        });
        result.replaceChildren(...kids, ...answers);
      }
      return { node, say, fill: (text) => { question.value = text; node.open = true; say(); question.focus(); node.scrollIntoView({ block: "nearest" }); } };
    }

    function addCard(item, key = item.id) {
      const card = makeCard(item, key);
      cards.set(key, card);
      return card;
    }

    function addDraft(ready) {
      drafts += 1;
      const card = addCard({ id: "", name: "", words: [], resources: [], steps: "", on: true, incidents: false, severities: [], ...ready }, `draft-${drafts}`);
      card.node.classList.add("is-draft");
      list.prepend(card.node);
      drawState();
      card.focus();
      card.node.scrollIntoView({ block: "nearest" });
    }

    function drawStarters() {
      const starter = (title, text, onClick) => {
        const node = el("button", "rc-starter", el("b", "", title), el("span", "", text));
        node.type = "button";
        node.addEventListener("click", onClick);
        return node;
      };
      const inEnglish = t("ko", "en") === "en";
      starters.replaceChildren(
        starter(t("직접 쓰기", "Write your own"), t("우리 팀이 하던 순서 그대로", "In the order your team works"), () => addDraft({})),
        ...READY.map((ready) => starter(one(ready.name), one(ready.why), () => addDraft({ name: one(ready.name), words: ready.words[inEnglish ? 1 : 0], steps: one(ready.steps) }))));
    }

    function drawState() {
      const saved = [...cards.values()].filter((card) => !card.isDraft()).length;
      const isFull = saved >= most;
      starters.querySelectorAll("button").forEach((node) => { node.disabled = isFull || !canSave; });
      note.textContent = !canSave ? one(ERRORS.db_writes_disabled) : isFull ? t(`${most}개까지 저장할 수 있습니다.`, `Up to ${most} procedures can be saved.`) : "";
      note.hidden = !note.textContent;
      opener.querySelector("small").textContent = saved ? String(saved) : "";
      list.querySelector(".fp-state")?.remove();
      if (!cards.size) list.append(parts().state("empty", { title: t("저장한 절차가 없습니다", "No procedure yet"), text: t("위의 예에서 시작해 우리 팀에 맞게 고치세요.", "Start from an example above and make it fit your team.") }));
    }

    async function read() {
      const clear = () => list.querySelectorAll(".fp-state, .fp-loading").forEach((node) => node.remove());
      try {
        const got = await parts().fetchJson(API);
        most = got.most;
        canSave = got.can_save === true;
        studiesOn = got.studies_on === true;
        clear();
        const known = new Set(got.items.map((item) => item.id));
        [...cards.entries()].forEach(([key, card]) => {
          if (card.isDraft() || known.has(key)) { card.show(); return; }
          card.node.remove();
          cards.delete(key);
        });
        got.items.forEach((item) => (cards.has(item.id) ? cards.get(item.id).update(item) : list.append(addCard(item).node)));
        drawState();
      } catch (err) {
        clear();
        list.prepend(parts().failure(err, read));
      }
    }

    function openView(push) {
      if (!page.hidden) return;
      // Only one view stands over the conversation.
      window.dispatchEvent(new CustomEvent("fdai:chat-view", { detail: "procedures" }));
      page.hidden = false;
      stage.classList.add("is-checks");
      opener.setAttribute("aria-current", "page");
      document.getElementById("cdWorkspace").classList.remove("left-open-mobile");
      document.getElementById("cdMobileScrim").hidden = true;
      if (push) window.history.pushState({ procedures: true }, "", VIEW);
      if (!cards.size) list.replaceChildren(parts().loading(3));
      read();
      document.getElementById("cdProceduresTitle").focus({ preventScroll: true });
    }
    function hideView() {
      if (page.hidden) return;
      page.hidden = true;
      stage.classList.remove("is-checks");
      opener.removeAttribute("aria-current");
    }
    function closeView() {
      if (page.hidden) return;
      hideView();
      if (new URLSearchParams(window.location.search).get("view") === "procedures") window.history.replaceState(null, "", "/chat");
    }

    window.addEventListener("beforeunload", (ev) => {
      if ([...cards.values()].some((card) => card.isDirty())) ev.preventDefault();
    });
    window.addEventListener("fdai:chat-carried", () => { if (!page.hidden) read(); });
    window.addEventListener("fdai:chat-view", (ev) => { if (ev.detail !== "procedures") hideView(); });
    document.addEventListener("DOMContentLoaded", () => {
      const say = (node, ko, en) => { node.textContent = t(ko, en); };
      say(opener.querySelector("span"), "팀 절차", "Team procedures");
      say(document.getElementById("cdProceduresTitle"), "팀 절차", "Team procedures");
      say(document.getElementById("cdProceduresBack"), "대화로 돌아가기", "Back to the chat");
      say(page.querySelector(".rc-lead"), "팀이 장애를 다루는 순서를 적어 두면 FDAI가 맞는 질문과 인시던트에서 그대로 따릅니다. 바꾸는 작업은 지금처럼 승인을 받습니다.", "Write down how your team works a fault, and FDAI follows it for matching questions and incidents. Changes still need an approval.");
      starters.setAttribute("aria-label", t("새 절차", "New procedure"));
      drawStarters();
      opener.addEventListener("click", () => openView(true));
      document.getElementById("cdProceduresBack").addEventListener("click", closeView);
      document.getElementById("cdSessionList").addEventListener("click", closeView);
      document.getElementById("cdNewChatBtn").addEventListener("click", closeView);
      const isAsked = () => new URLSearchParams(window.location.search).get("view") === "procedures";
      window.addEventListener("popstate", () => { if (isAsked()) openView(false); else closeView(); });
      if (isAsked()) openView(false);
    });
  })();
