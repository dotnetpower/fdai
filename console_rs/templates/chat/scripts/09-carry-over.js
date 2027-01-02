// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

  /* Regular checks, team procedures and saved queries go to another installation as one file. The file holds no
     keys, no people and no results. Each entry is added through the same request as one that a person writes,
     so the server checks it again. What runs by itself arrives switched off. */
  (() => {
    const buttons = [...document.querySelectorAll("[data-carry-over]")];
    if (!buttons.length) return;
    const KIND = "fdai-chat-settings";
    const MOST_BYTES = 1000000;
    const GROUPS = [
      {
        key: "checks", api: "/api/v1/chat/checks", name: ["정기 점검", "Regular checks"],
        fields: ["name", "question", "lang", "cadence", "weekday", "day_of_month", "at", "timezone", "only_changes", "max_runs"], off: { enabled: false },
      },
      { key: "procedures", api: "/api/v1/chat/procedures", name: ["팀 절차", "Team procedures"], fields: ["name", "words", "resources", "steps", "incidents", "severities"], off: { on: false } },
      { key: "queries", api: "/api/v1/chat/queries", name: ["저장한 쿼리", "Saved queries"], fields: ["name", "about", "target", "query", "hours"], off: {} },
    ];
    const ERRORS = {
      too_many_checks: ["점검을 더 저장할 수 없습니다.", "No more checks can be saved."],
      too_many_procedures: ["절차를 더 저장할 수 없습니다.", "No more procedures can be saved."],
      too_many_queries: ["쿼리를 더 저장할 수 없습니다.", "No more queries can be saved."],
      invalid_target: ["조회할 곳의 이름을 적어 주세요.", "Write the name of the place to read."],
      query_not_allowed: ["조회만 하는 쿼리가 아닙니다.", "This query does more than read."],
      db_writes_disabled: ["이 콘솔은 저장이 꺼져 있습니다.", "Saving is switched off in this Console."],
    };
    const parts = () => window.FdaiParts;
    const t = (ko, en) => parts().tx(ko, en);
    const one = (pair) => t(pair[0], pair[1]);
    const el = (tag, cls, ...kids) => {
      const node = document.createElement(tag);
      if (cls) node.className = cls;
      node.append(...kids.filter((kid) => kid !== null && kid !== undefined && kid !== ""));
      return node;
    };
    const own = (node) => { node.setAttribute("data-i18n-skip", ""); return node; };
    const box = (label, checked) => {
      const input = el("input");
      input.type = "checkbox";
      input.checked = checked;
      return [input, el("label", "pr-box", input, label)];
    };
    const picked = (item, fields) => Object.fromEntries(fields.filter((field) => item[field] !== undefined && item[field] !== null).map((field) => [field, item[field]]));
    let panel = null;

    async function listed() {
      const all = await Promise.all(GROUPS.map((group) => parts().fetchJson(group.api)));
      return GROUPS.map((group, at) => ({ group, items: all[at].items, canSave: all[at].can_save === true }));
    }

    function save(content) {
      const link = el("a");
      link.href = URL.createObjectURL(new Blob([JSON.stringify(content, null, 2)], { type: "application/json" }));
      link.download = `${KIND}-${content.made}.json`;
      document.body.append(link);
      link.click();
      link.remove();
      window.setTimeout(() => URL.revokeObjectURL(link.href), 60000);
    }

    function exportPart(lists) {
      const boxes = lists.map(({ group, items }) => {
        const [input, label] = box(el("span", "", `${one(group.name)} ${items.length}`), items.length > 0);
        input.disabled = !items.length;
        return { group, items, input, label };
      });
      const button = parts().button({
        label: t("내보내기", "Export"), onClick: () => {
          const content = { kind: KIND, version: 1, made: new Date().toISOString().slice(0, 10) };
          boxes.forEach(({ group, items, input }) => { if (input.checked) content[group.key] = items.map((item) => picked(item, group.fields)); });
          save(content);
        },
      });
      const show = () => { button.disabled = !boxes.some(({ input }) => input.checked); };
      boxes.forEach(({ input }) => input.addEventListener("change", show));
      show();
      return el("div", "co-part", el("b", "", t("이 설치에서 파일로", "From this installation to a file")), el("div", "pr-boxes", ...boxes.map(({ label }) => label)), el("div", "rc-actions", button),
        el("p", "sq-hint", t("비밀번호나 연결 키는 들어가지 않습니다. 리소스 이름과 질문은 들어가니 누구에게 보낼지 확인하세요.", "It holds no passwords and no keys. It does hold resource names and questions, so mind who gets it.")));
    }

    /** What the file holds, or why it is none of ours. */
    async function contentOf(file) {
      const wrong = new Error(t("FDAI에서 내보낸 파일이 아닙니다.", "This file was not exported by FDAI."));
      if (file.size > MOST_BYTES) throw wrong;
      const content = await file.text().then(JSON.parse).catch(() => { throw wrong; });
      if (!content || content.kind !== KIND) throw wrong;
      if (content.version !== 1) throw new Error(t("더 새로운 FDAI에서 만든 파일입니다. 이 설치를 먼저 업데이트하세요.", "The file comes from a newer FDAI. Update this installation first."));
      return GROUPS.map((group) => (Array.isArray(content[group.key]) ? content[group.key] : [])
        .filter((item) => item && typeof item === "object" && typeof item.name === "string" && item.name.trim()).slice(0, 100)
        .map((item) => ({ group, item: picked(item, group.fields) }))).flat();
    }

    /** A name that nobody has here yet. */
    function freeName(name, taken) {
      let free = name;
      for (let n = 2; taken.has(free.toLowerCase()); n += 1) free = `${name.slice(0, 74)} (${n})`;
      taken.add(free.toLowerCase());
      return free;
    }

    function importPart(lists) {
      const choose = el("input");
      choose.type = "file";
      choose.accept = ".json,application/json";
      choose.hidden = true;
      const error = el("p", "rc-error"), place = el("div", "co-list");
      error.setAttribute("role", "alert");
      const open = parts().button({ label: t("파일 고르기", "Choose a file"), onClick: () => choose.click() });
      open.disabled = !lists.every((list) => list.canSave);
      choose.addEventListener("change", async () => {
        error.textContent = "";
        place.replaceChildren();
        try {
          const found = await contentOf(choose.files[0]);
          if (!found.length) throw new Error(t("파일에 옮길 것이 없습니다.", "The file holds nothing to add."));
          draw(found);
        } catch (err) { error.textContent = err.message; }
        choose.value = "";
      });

      function draw(found) {
        const taken = new Map(lists.map(({ group, items }) => [group.key, new Set(items.map((item) => item.name.toLowerCase()))]));
        const rows = found.map(({ group, item }) => {
          const isHere = taken.get(group.key).has(item.name.toLowerCase());
          // One that is here already is most likely the same, so it is added only when asked for.
          const [input, label] = box(own(el("span", "", item.name)), !isHere);
          const state = el("small", "", isHere ? t("같은 이름이 이미 있음", "This name is here already") : "");
          let target = null;
          if (group.key === "queries") {
            target = el("input", "cs-input");
            target.type = "text";
            target.maxLength = 400;
            target.value = item.target || "";
            target.setAttribute("aria-label", t("이 설치에서 조회할 곳", "Place to read in this installation"));
          }
          return { group, item, input, state, target, node: el("li", "", label, el("span", "co-kind", one(group.name)), target, state) };
        });
        const button = parts().button({ label: "", kind: "main", onClick: run });
        const show = () => {
          const count = rows.filter(({ input }) => input.checked && !input.disabled).length;
          button.textContent = t(`${count}개 가져오기`, `Import ${count}`);
          button.disabled = !count;
        };
        rows.forEach(({ input }) => input.addEventListener("change", show));

        async function run() {
          button.disabled = true;
          let added = 0;
          for (const entry of rows.filter(({ input }) => input.checked && !input.disabled)) {
            const { group, item, input, state, target } = entry;
            const names = taken.get(group.key), name = freeName(item.name.trim(), names);
            const body = { ...item, ...group.off, name, ...(target ? { target: target.value.trim() } : {}) };
            const res = await fetch(group.api, { method: "POST", headers: { "content-type": "application/json", accept: "application/json" }, body: JSON.stringify(body) }).catch(() => null);
            const data = (res && await res.json().catch(() => null)) || {};
            if (res && res.ok) {
              added += 1;
              input.disabled = true;
              if (target) target.disabled = true;
              state.className = "";
              state.textContent = name === item.name.trim() ? t("추가함", "Added") : t(`"${name}"로 추가함`, `Added as "${name}"`);
            } else {
              names.delete(name.toLowerCase());
              state.className = "co-failed";
              state.textContent = ERRORS[data.error] ? one(ERRORS[data.error]) : res && res.status === 403 ? t("추가할 권한이 없습니다.", "You do not have permission to add it.") : t("이 내용으로는 추가할 수 없습니다.", "It could not be added as it is.");
            }
          }
          show();
          if (added) {
            window.fdaiToast(t(`${added}개를 가져왔습니다.`, `${added} added.`));
            window.dispatchEvent(new CustomEvent("fdai:chat-carried"));
          }
        }
        show();
        place.replaceChildren(el("ul", "", ...rows.map(({ node }) => node)), el("div", "rc-actions", button),
          el("p", "sq-hint", t("점검과 절차는 꺼진 채로 들어옵니다. 내용을 확인하고 켜세요. 외부에서 부르는 점검은 새 주소와 키를 받아 연결해야 합니다.", "Checks and procedures arrive switched off. Look at them and switch them on. A check that is called from outside gets a new address and key.")));
      }
      return el("div", "co-part", el("b", "", t("파일에서 이 설치로", "From a file to this installation")), el("div", "rc-actions", open, choose), error, place);
    }

    async function toggle(button) {
      const isOpen = panel && panel.previousElementSibling === button.closest(".rc-title");
      close();
      if (isOpen) return;
      panel = el("section", "fp-card co-panel", parts().loading(2));
      panel.setAttribute("aria-label", t("다른 설치로 옮기기", "Move to another installation"));
      button.closest(".rc-title").after(panel);
      button.setAttribute("aria-expanded", "true");
      const mine = panel;
      try {
        const lists = await listed();
        mine.replaceChildren(exportPart(lists), importPart(lists));
      } catch (err) {
        mine.replaceChildren(parts().failure(err, () => { close(); toggle(button); }));
      }
    }
    function close() {
      panel?.remove();
      panel = null;
      buttons.forEach((button) => button.setAttribute("aria-expanded", "false"));
    }

    window.addEventListener("fdai:chat-view", close);
    document.addEventListener("DOMContentLoaded", () => buttons.forEach((button) => {
      button.textContent = t("다른 설치로 옮기기", "Move to another installation");
      button.addEventListener("click", () => toggle(button));
    }));
  })();
