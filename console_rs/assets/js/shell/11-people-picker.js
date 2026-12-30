// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

/* Fields that ask for a person: search by a part of the name or the email, choose, or type an address.

   <input data-person-search="id">     saves the object ID, shows the email (groups: the name)
   <input data-person-search="mail">   an email address
   <input data-person-search="mails">  several addresses with commas
   <input data-person-search="label">  a free text for a record, "Name (email)"
   data-person-kind="person|group"     only people, or only groups
   data-person-name="ID"               field that gets the display name
   data-person-kind-field="ID"         select that gets "user" or "group"
   data-person-recorded                prefer the ID of an existing role record

   Read a field with fdaiPeoplePicker.read(input): { ok, id, name, chosen }. */
(() => {
  const URL_SEARCH = "/api/v1/settings/iam/directory";
  const isEn = () => (document.documentElement.lang || "").toLowerCase().startsWith("en");
  const tx = (ko, en) => (isEn() ? en : ko);
  const EMAIL = /^[^\s@,;]+@[^\s@,;]+\.[^\s@,;]+$/;
  const GUID = /^[0-9a-f]{8}(-[0-9a-f]{4}){3}-[0-9a-f]{12}$/i;
  const picks = new WeakMap(); // input -> { text, id, name }
  const same = (a, b) => Boolean(a) && String(a).toLowerCase() === String(b || "").toLowerCase();

  /** What is searched for: without a Korean letter that is still being typed, and only the last address. */
  const wordOf = (input, value) => {
    const raw = input.dataset.personSearch === "mails" ? String(value).split(/[,;\n]/).pop() : String(value);
    return raw.replace(/[\u3131-\u318e]+$/, "").trim();
  };

  const noteOf = (input) => {
    let note = document.getElementById(`${input.id}Person`);
    if (!note) {
      note = document.createElement("span");
      note.id = `${input.id}Person`;
      note.className = "fdai-person-note";
      note.setAttribute("role", "status");
      note.setAttribute("data-i18n-skip", "");
      (input.closest(".cs-ac-wrap") || input).after(note);
    }
    return note;
  };
  const say = (input, text) => {
    if (input.dataset.personSearch !== "id") return;
    const note = noteOf(input);
    note.textContent = text || "";
    note.hidden = !text;
  };

  const kindWord = (p) => (p.kind === "group" ? tx("그룹", "Group") : p.guest ? tx("게스트", "Guest") : "");
  const describe = (p) => [p.name || p.email, p.name ? p.email : "", kindWord(p)].filter(Boolean).join(" · ");

  const textFor = (input, p) => {
    const mode = input.dataset.personSearch;
    if (mode === "mail" || mode === "mails") return p.email;
    if (mode === "label") return p.name && p.email ? `${p.name} (${p.email})` : p.name || p.email || p.id;
    return p.email || p.name || p.id;
  };

  function fillOthers(input, p) {
    const nameField = document.getElementById(input.dataset.personName || "");
    if (nameField && p.name) nameField.value = p.name;
    const kindField = document.getElementById(input.dataset.personKindField || "");
    if (kindField) kindField.value = p.kind === "group" ? "group" : "user";
  }

  function choose(input, p) {
    const text = textFor(input, p);
    if (input.dataset.personSearch === "mails") {
      const before = input.value.split(/[,;\n]/).slice(0, -1).map((s) => s.trim()).filter((s) => s && !same(s, text));
      input.value = [...before, text].join(", ");
    } else {
      input.value = text;
      picks.set(input, { text, id: (input.hasAttribute("data-person-recorded") && p.recorded_as) || p.id, name: p.name || p.email });
      fillOthers(input, p);
      say(input, describe(p));
    }
    input.removeAttribute("aria-invalid");
    input.classList.remove("sl-input-invalid");
    input.dispatchEvent(new CustomEvent("input", { bubbles: true, detail: { chosen: true } }));
    input.dispatchEvent(new Event("change", { bubbles: true }));
  }

  /** Why the list may be incomplete, and what to do then. */
  function noteFor(input, res) {
    const typed = input.dataset.personSearch === "id"
      ? tx("이메일이나 개체 ID를 직접 입력해도 됩니다.", "You can also type an email or an object ID.")
      : tx("이메일을 직접 입력해도 됩니다.", "You can also type an email.");
    const missing = [res.people === "denied" ? "User.ReadBasic.All" : "", res.groups === "denied" ? "Group.ReadBasic.All" : ""].filter(Boolean);
    const all = [res.people, res.groups];
    if (res.people === "denied") {
      return tx(`조직 전체에서 찾을 권한이 없어 이 콘솔에 기록된 사람만 찾았습니다. ${typed} Entra 관리자가 콘솔 ID에 ${missing.join(", ")} 권한을 주면 모두 찾을 수 있습니다.`,
        `Only people in the records of this Console were searched, because it may not read the directory. ${typed} To search everybody, an Entra administrator grants ${missing.join(", ")} to the Console identity.`);
    }
    if (all.includes("signed_out")) {
      return tx(`Azure에 로그인되어 있지 않아 이 콘솔에 기록된 사람만 찾았습니다. ${typed}`, `Only people in the records of this Console were searched, because it is not signed in to Azure. ${typed}`);
    }
    if (all.includes("unreachable")) {
      return tx(`Microsoft Entra에 연결하지 못해 일부만 찾았을 수 있습니다. ${typed}`, `Microsoft Entra did not answer, so the list may be incomplete. ${typed}`);
    }
    if (res.groups === "denied") {
      return tx("그룹은 찾을 권한이 없습니다. 그룹은 개체 ID를 직접 입력하세요.", "Groups cannot be searched without permission. Type the object ID of a group.");
    }
    return res.more ? tx("더 있습니다. 이름이나 이메일을 더 입력해 좁히세요.", "There are more. Type more of the name or email.") : "";
  }

  async function search(input, q, signal) {
    const mode = input.dataset.personSearch;
    const params = new URLSearchParams({ q });
    if (input.dataset.personKind) params.set("kind", input.dataset.personKind);
    if (mode === "mail" || mode === "mails") params.set("mail", "true");
    const answer = await fetch(`${URL_SEARCH}?${params}`, { signal, headers: { accept: "application/json" }, cache: "no-store" });
    if (!answer.ok) throw Object.assign(new Error(`HTTP ${answer.status}`), { status: answer.status });
    const res = await answer.json();
    const found = Array.isArray(res.items) ? res.items : [];
    // The whole address of one person counts as chosen, so that the right account is saved.
    const exact = found.filter((p) => same(p.email, q) || same(p.sign_in_name, q) || same(p.id, q));
    if (mode === "id" && exact.length === 1 && same(input.value.trim(), q)) {
      const p = exact[0];
      picks.set(input, { text: input.value.trim(), id: (input.hasAttribute("data-person-recorded") && p.recorded_as) || p.id, name: p.name || p.email });
      fillOthers(input, p);
      say(input, describe(p));
    }
    return {
      heading: tx(`${found.length}${res.more ? "+" : ""}건 찾음`, `${found.length}${res.more ? "+" : ""} found`),
      emptyText: tx(`'${q}'와 맞는 사람을 찾지 못했습니다.`, `Nobody matches "${q}".`),
      note: noteFor(input, res) || (found.length ? "" : tx("이름의 앞부분이나 이메일로 다시 찾아 보세요.", "Try the start of the name, or the email.")),
      items: found.map((p) => ({
        person: p,
        id: p.id,
        name: p.name || p.email || p.sign_in_name || p.id,
        subHint: p.email || (p.kind === "group" ? tx("이메일 없는 그룹", "Group without an email") : p.sign_in_name || p.id),
        typeLabel: kindWord(p),
        icon: "/azure-icons/users.svg",
      })),
    };
  }

  function mount(input) {
    if (!(input instanceof HTMLInputElement) || input.dataset.personReady === "1" || typeof window.fdaiMountResourceAutocomplete !== "function") return;
    input.dataset.personReady = "1";
    input.autocomplete = "off";
    input.spellcheck = false;
    let filled = ""; // the name that this field filled in
    const nameField = document.getElementById(input.dataset.personName || "");
    input.addEventListener("input", (ev) => {
      const pick = picks.get(input);
      if (ev.detail?.chosen) { filled = pick?.name || ""; return; }
      if (!pick || pick.text === input.value.trim()) return;
      // Another person is typed now. The name of the last one must not be saved with this one.
      if (nameField && nameField.value === pick.name) nameField.value = "";
      picks.delete(input);
      filled = "";
      say(input, "");
    });
    window.fdaiMountResourceAutocomplete({
      input,
      debounceMs: 250,
      loadingText: () => tx("찾는 중", "Searching"),
      fetchSync: (value) => {
        const pick = picks.get(input);
        // A chosen person is not searched again just because somebody enters the field.
        return (pick && pick.text === String(value).trim()) || wordOf(input, value).length < 2 ? { hide: true } : null;
      },
      fetchItems: async (value, { signal } = {}) => {
        try {
          return await search(input, wordOf(input, value), signal);
        } catch (err) {
          if (err?.name === "AbortError") throw err;
          return {
            items: [],
            heading: tx("검색하지 못했습니다", "The search did not work"),
            emptyText: err?.status === 401 ? tx("로그인이 끝났습니다. 다시 로그인하세요.", "Your sign-in has ended. Sign in again.") : tx("잠시 뒤 다시 시도하거나 이메일을 직접 입력하세요.", "Try again in a moment, or type the email."),
          };
        }
      },
      onSelect: (item) => choose(input, item.person),
      onClear: () => { clear(input); input.dispatchEvent(new Event("input", { bubbles: true })); },
    });
  }

  function clear(input) {
    if (!input) return;
    const pick = picks.get(input);
    const nameField = document.getElementById(input.dataset.personName || "");
    if (pick && nameField && nameField.value === pick.name) nameField.value = "";
    picks.delete(input);
    input.value = "";
    const button = input.closest(".cs-ac-wrap")?.querySelector(".cs-ac-clear");
    if (button) button.hidden = true;
    say(input, "");
  }

  /** A person that a button on the page already knows. */
  function set(input, { id, name = "" }) {
    if (!input) return;
    const text = EMAIL.test(id) || !name || same(id, name) ? id : name;
    input.value = text;
    picks.set(input, { text, id, name: name || id });
    say(input, text === id ? "" : describe({ name, email: "" }));
  }

  function read(input) {
    const text = String(input?.value || "").trim();
    const pick = input && picks.get(input);
    if (pick && pick.text === text) return { ok: true, id: pick.id, name: pick.name, chosen: true };
    return { ok: EMAIL.test(text) || GUID.test(text), id: text, name: "", chosen: false };
  }

  /** Asks for one person in a dialog. Resolves to the text, or "" when it was closed. */
  function ask({ title, action, value = "" }) {
    return new Promise((resolve) => {
      const dialog = document.createElement("dialog");
      dialog.className = "fdai-person-ask";
      dialog.setAttribute("aria-labelledby", "fdaiPersonAskTitle");
      const form = document.createElement("form");
      form.method = "dialog";
      const head = document.createElement("h3");
      head.id = "fdaiPersonAskTitle";
      head.textContent = title;
      const input = document.createElement("input");
      Object.assign(input, { type: "text", className: "cs-input", id: "fdaiPersonAskInput", value, maxLength: 120, placeholder: tx("이름 또는 이메일", "Name or email") });
      input.dataset.personSearch = "label";
      input.setAttribute("aria-labelledby", "fdaiPersonAskTitle");
      const foot = document.createElement("div");
      foot.className = "toolbar-inline";
      const no = Object.assign(document.createElement("button"), { type: "button", className: "cs-btn", textContent: tx("취소", "Cancel") });
      const yes = Object.assign(document.createElement("button"), { type: "submit", className: "cs-btn cs-btn-accent", textContent: action });
      const sync = () => { yes.disabled = input.value.trim().length < 2; };
      input.addEventListener("input", sync);
      no.addEventListener("click", () => dialog.close(""));
      form.addEventListener("submit", (ev) => { ev.preventDefault(); dialog.close(input.value.trim()); });
      dialog.addEventListener("close", () => { const text = dialog.returnValue; dialog.remove(); resolve(text); });
      foot.append(no, yes);
      form.append(head, input, foot);
      dialog.append(form);
      document.body.append(dialog);
      dialog.returnValue = "";
      sync();
      mount(input);
      dialog.showModal();
      input.focus();
    });
  }

  const mountAll = () => document.querySelectorAll("input[data-person-search]").forEach(mount);
  // Fields that a script draws later are ready when somebody enters them.
  document.addEventListener("focusin", (ev) => { if (ev.target instanceof HTMLInputElement && ev.target.dataset.personSearch) mount(ev.target); }, true);
  if (document.readyState === "loading") document.addEventListener("DOMContentLoaded", mountAll, { once: true });
  else mountAll();

  window.fdaiPeoplePicker = { mount, clear, set, read, ask };
})();
