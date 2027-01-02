// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

    /* What a look for a cause taught about the environment, offered as a note: window.fdaiLesson({ text, target }).
       Nothing is kept until a person saves it, and the person may correct the words before. The answer is null
       when this browser already settled the same lesson. */
    (() => {
      const KEY = "fdai-lessons";
      const settled = () => { try { return JSON.parse(localStorage.getItem(KEY)) || []; } catch { return []; } };
      const settle = (text) => { try { localStorage.setItem(KEY, JSON.stringify([text, ...settled()].slice(0, 50))); } catch { /* it is offered again */ } };

      window.fdaiLesson = (lesson) => {
        const first = String(lesson?.text || "").trim(), target = String(lesson?.target || "").trim();
        if (!first || !window.FdaiParts || settled().includes(first)) return null;
        const t = window.FdaiParts.tx;
        const text = document.createElement("textarea");
        text.className = "cs-input fdai-lesson-text";
        text.value = first;
        text.maxLength = 500;
        text.rows = 2;
        text.setAttribute("aria-label", t("메모 내용", "Text of the note"));
        text.setAttribute("data-i18n-skip", "");
        const said = document.createElement("p");
        said.className = "fdai-lesson-said";
        said.setAttribute("role", "status");
        const scope = target ? t(`대상: ${target}`, `About: ${target}`) : t("대상: 전체", "About: everything");
        said.textContent = scope;
        const box = document.createElement("div");
        box.className = "fdai-lesson";
        const end = (words) => { settle(first); said.textContent = words; box.replaceChildren(said); };
        const save = window.FdaiParts.button({ label: t("메모로 저장", "Save as a note"), kind: "normal", onClick: async () => {
          const body = text.value.trim().replace(/\s+/g, " ");
          if (body.length < 10) { said.textContent = t("10자 이상 적어 주세요.", "Write at least 10 characters."); return; }
          save.disabled = true;
          const res = await fetch("/api/v1/settings/memory", {
            method: "POST", credentials: "same-origin", headers: { "content-type": "application/json", accept: "application/json" },
            body: JSON.stringify({ scope: target ? "resource" : "subscription", scope_ref: target || "subscription", body, ttl_days: 90 }),
          }).catch(() => null);
          const data = (res && await res.json().catch(() => null)) || {};
          if (res?.ok && data.persisted) {
            end(t("메모로 저장했습니다. 90일 동안 참고합니다.", "Saved as a note. FDAI uses it for 90 days."));
            const way = document.createElement("a");
            way.href = "/settings/memory";
            way.textContent = t("메모 열기", "Open the notes");
            said.append(" ", way);
            return;
          }
          save.disabled = false;
          said.textContent = res?.status === 401 || res?.status === 403 ? t("메모를 저장할 권한이 없습니다.", "You do not have permission to save notes.")
            : res?.status === 422 ? t("저장할 수 없는 내용입니다. 암호나 키가 들어 있는지 확인해 주세요.", "This cannot be saved. Check whether it holds a password or a key.")
              : res?.ok ? t("이 콘솔은 저장이 꺼져 있습니다.", "Saving is switched off in this Console.") : t("저장하지 못했습니다. 잠시 후 다시 시도해 주세요.", "It was not saved. Please try again in a moment.");
        } });
        const no = window.FdaiParts.button({ label: t("저장 안 함", "Do not save"), kind: "quiet", onClick: () => end(t("저장하지 않았습니다.", "Nothing was saved.")) });
        const foot = document.createElement("div");
        foot.className = "fdai-lesson-foot";
        foot.append(save, no, said);
        box.append(text, foot);
        return box;
      };
    })();
