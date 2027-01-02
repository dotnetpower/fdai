// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

  // Remarks below a code block with Azure CLI commands: an option that does not exist, a needed one that is
  // missing, or a resource that FDAI does not know. Nothing is said when nothing was found.

  const commandNotes = new Map();
  let commandBlocks = [];
  /** The remarks for one code block. All blocks of a page that is being drawn go in one request. */
  function checkedCommands(text) {
    if (!commandNotes.has(text)) {
      commandNotes.set(text, new Promise((done) => {
        if (!commandBlocks.length) window.setTimeout(sendCommandBlocks, 60);
        commandBlocks.push({ text, done });
      }));
    }
    return commandNotes.get(text);
  }
  async function sendCommandBlocks() {
    const asked = commandBlocks;
    commandBlocks = [];
    for (let at = 0; at < asked.length; at += 40) {
      const part = asked.slice(at, at + 40);
      let blocks = [];
      try {
        const res = await fetch("/api/v1/chat/check-commands", {
          method: "POST", headers: { "content-type": "application/json", accept: "application/json" }, body: JSON.stringify({ blocks: part.map((one) => one.text) }),
        });
        blocks = res.ok ? (await res.json()).blocks || [] : [];
      } catch (_e) { /* the commands stay without remarks */ }
      part.forEach((one, i) => {
        if (!blocks[i]) commandNotes.delete(one.text); // asked again when the answer is drawn again
        one.done(blocks[i]?.notes || []);
      });
    }
  }

  function buildCommandNotes(text) {
    if (!/(^|[\s(;|&])az\s+[a-z]/m.test(text) || text.length > 20000) return null;
    const list = el("ul", { className: "ed-cmd-notes", role: "note", hidden: true, "aria-label": tUi("명령 사전 확인", "Check of the command") });
    checkedCommands(text).then((notes) => {
      if (!notes.length) return;
      list.replaceChildren(...notes.slice(0, 6).map((note) => el("li", { className: note.wrong ? "is-wrong" : "" }, [
        el("strong", {}, note.wrong ? tUi("고쳐야 함", "Needs a fix") : tUi("확인 필요", "Check first")),
        el("span", {}, tUi(note.ko, note.en)),
      ])));
      list.hidden = false;
    });
    return list;
  }
