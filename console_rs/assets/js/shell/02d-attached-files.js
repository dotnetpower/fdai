// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

  /* Up to five files for the next question. The chat drawer and the chat page both use it.
     `host` shows one chip for each file. `hooks.big` shows the way for a file that is too large to upload. */
  window.fdaiAttachedFiles = function (host, hooks) {
    const MAX_FILES = 5;
    const MAX_BYTES = 160 * 1024 * 1024;
    let files = [];
    const english = () => String(document.documentElement.lang || "").toLowerCase().startsWith("en");
    const tx = (ko, en) => (english() ? en : ko);
    const nameOf = (f) => String(f.name || "").split(/[\\/]/).pop().replace(/[\u0000-\u001f\u007f]/g, "").trim().slice(0, 120) || "attachment";
    const sizeOf = (f) => `${Math.max(1, Math.round((Number(f.size) || 0) / 1024)).toLocaleString()} KB`;

    function draw() {
      if (!host) return;
      host.hidden = files.length === 0;
      host.replaceChildren(...files.map((file) => {
        const chip = document.createElement("span");
        chip.className = "cs-badge tone-live chat-attached-file";
        chip.dataset.attachedFile = "";
        const name = document.createElement("span");
        name.textContent = `${nameOf(file)} (${sizeOf(file)})`;
        name.title = nameOf(file);
        name.setAttribute("data-i18n-skip", "");
        const remove = document.createElement("button");
        remove.type = "button";
        remove.textContent = "×";
        remove.setAttribute("aria-label", tx(`${nameOf(file)} 첨부 제거`, `Remove ${nameOf(file)}`));
        remove.addEventListener("click", () => {
          files = files.filter((kept) => kept !== file);
          draw();
          hooks.changed?.();
        });
        chip.append(name, remove);
        return chip;
      }));
    }

    async function add(picked) {
      const before = files.length;
      let left = 0;
      for (const file of Array.from(picked || [])) {
        if (files.some((kept) => kept.name === file.name && kept.size === file.size && kept.lastModified === file.lastModified)) continue;
        if (files.length >= MAX_FILES) {
          left += 1;
          continue;
        }
        const engine = window.fdaiChatEngine;
        const info = engine?.inspectAttachmentPreflight ? await engine.inspectAttachmentPreflight(file) : null;
        if (info?.offloadToCli) {
          hooks.big(info);
          continue;
        }
        if (files.reduce((sum, kept) => sum + kept.size, file.size) > MAX_BYTES) {
          hooks.say(tx("첨부 파일은 모두 합쳐 160 MB까지 올릴 수 있습니다.", "The attached files can have up to 160 MB together."));
          continue;
        }
        files.push(file);
      }
      draw();
      if (left) hooks.say(tx(`파일은 질문 하나에 ${MAX_FILES}개까지 첨부할 수 있어 ${left}개는 뺐습니다.`, `One question can have up to ${MAX_FILES} files, so ${left} were left out.`));
      else if (files.length > before) hooks.say(tx("파일을 첨부했습니다. 원본은 저장하지 않고, 글만 암호화해 30분 보관합니다.", "Attached. The file itself is not stored, its text stays encrypted for 30 minutes."));
      hooks.changed?.();
    }

    function clear() {
      files = [];
      draw();
    }

    return {
      add,
      clear,
      count: () => files.length,
      /** The files and their names for the question that is sent now. */
      take() {
        const taken = { files, names: files.map(nameOf) };
        clear();
        return taken;
      },
    };
  };
