/** Multi-Deck Home Gallery view and Create/Rename/Duplicate/Delete/Import actions. */
import { api } from "./api.js";
import { $, escapeHtml, showToast, state } from "./state.js";

function formatUpdatedAt(iso) {
  if (!iso) return "";
  try {
    const d = new Date(iso);
    return d.toLocaleString("ko-KR", {
      month: "short",
      day: "numeric",
      hour: "2-digit",
      minute: "2-digit",
    });
  } catch {
    return "";
  }
}

function getThemeColors(themeId) {
  const t = state.customThemesById.get(themeId) ?? state.themes.find((item) => item.id === themeId);
  const p = t?.palette ?? {};
  const darkCover = Boolean(t?.layout?.coverDark ?? themeId?.includes("navy") ?? themeId?.includes("slate"));
  const bg = darkCover ? `#${p.darkBg ?? "0F172A"}` : `#${p.lightBg ?? "F8FAFC"}`;
  const fg = darkCover ? "#F8FAFC" : "#0F172A";
  const accent = `#${p.accent1 ?? "0F62FE"}`;
  return { bg, fg, accent, name: t?.name ?? themeId };
}

export function renderHomeDecks(callbacks) {
  const grid = $("deckGrid");
  if (!grid) return;
  const query = ($("homeSearchInput")?.value ?? "").trim().toLowerCase();
  const filtered = state.decks.filter((d) => {
    if (!query) return true;
    return `${d.title} ${d.coverTitle} ${d.theme}`.toLowerCase().includes(query);
  });

  if (filtered.length === 0) {
    grid.innerHTML = `<div class="deck-empty">조건에 맞는 프레젠테이션 덱이 없습니다. <strong>+ 새 덱 만들기</strong>로 시작해 보세요.</div>`;
    return;
  }

  grid.innerHTML = filtered
    .map((deck) => {
      const colors = getThemeColors(deck.theme);
      const badge = deck.isSample ? "기본 샘플" : "내 덱";
      const updated = deck.isSample ? "읽기 전용 · 복제 가능" : formatUpdatedAt(deck.updatedAt);
      return `<article class="deck-card" data-deck-id="${escapeHtml(deck.id)}">
        <div class="deck-cover" style="background:${colors.bg};color:${colors.fg};">
          <div class="deck-cover-top">
            <span class="deck-pill">${escapeHtml(badge)}</span>
            <span class="deck-pill">${deck.slideCount}장</span>
          </div>
          <div>
            <div class="deck-cover-title">${escapeHtml(deck.coverTitle || deck.title)}</div>
            <div class="deck-cover-sub">${escapeHtml(deck.coverSubtitle || deck.subject || colors.name)}</div>
          </div>
        </div>
        <div class="deck-card-body">
          <div class="deck-card-title" title="${escapeHtml(deck.title)}">${escapeHtml(deck.title)}</div>
          <div class="deck-card-meta">
            <span>${escapeHtml(colors.name)}</span>
            <span>${escapeHtml(updated)}</span>
          </div>
          <div class="deck-card-actions">
            <button class="btn primary sm" data-action="open" data-deck-id="${escapeHtml(deck.id)}" type="button">열기</button>
            <button class="btn sm" data-action="duplicate" data-deck-id="${escapeHtml(deck.id)}" type="button">복제</button>
            ${
              deck.isSample
                ? ""
                : `<button class="btn sm" data-action="rename" data-deck-id="${escapeHtml(deck.id)}" type="button">이름 변경</button>
                   <button class="btn sm danger" data-action="delete" data-deck-id="${escapeHtml(deck.id)}" type="button">삭제</button>`
            }
          </div>
        </div>
      </article>`;
    })
    .join("");

  grid.querySelectorAll(".deck-card").forEach((card) => {
    card.addEventListener("click", (e) => {
      const btn = e.target.closest("button[data-action]");
      const deckId = card.dataset.deckId;
      if (!btn) {
        callbacks.onOpenDeck(deckId);
        return;
      }
      e.stopPropagation();
      const action = btn.dataset.action;
      if (action === "open") callbacks.onOpenDeck(deckId);
      if (action === "duplicate") handleDuplicateDeck(deckId, callbacks);
      if (action === "rename") handleRenameDeck(deckId, callbacks);
      if (action === "delete") handleDeleteDeck(deckId, callbacks);
    });
  });
}

async function handleDuplicateDeck(deckId, callbacks) {
  try {
    const res = await api.duplicateDeck(deckId);
    showToast(`"${res.deck.ir.meta.title}" 복제 완료`);
    await callbacks.onRefreshDecks();
  } catch (err) {
    showToast(`복제 실패: ${err.message}`);
  }
}

async function handleRenameDeck(deckId, callbacks) {
  const existing = state.decks.find((d) => d.id === deckId);
  const next = window.prompt("새 덱 이름을 입력하세요:", existing?.title ?? "");
  if (!next || !next.trim() || next.trim() === existing?.title) return;
  try {
    await api.renameDeck(deckId, next.trim());
    showToast("덱 이름이 변경되었습니다.");
    await callbacks.onRefreshDecks();
  } catch (err) {
    showToast(`이름 변경 실패: ${err.message}`);
  }
}

async function handleDeleteDeck(deckId, callbacks) {
  const existing = state.decks.find((d) => d.id === deckId);
  if (!window.confirm(`"${existing?.title ?? deckId}" 덱을 삭제할까요? 이 작업은 되돌릴 수 없습니다.`)) {
    return;
  }
  try {
    await api.deleteDeck(deckId);
    showToast("덱이 삭제되었습니다.");
    await callbacks.onRefreshDecks();
  } catch (err) {
    showToast(`삭제 실패: ${err.message}`);
  }
}

export function wireHomeEvents(callbacks) {
  $("homeSearchInput")?.addEventListener("input", () => renderHomeDecks(callbacks));

  const openModal = () => {
    const sel = $("newDeckThemeSelect");
    if (sel) {
      sel.innerHTML = state.themes
        .map((t) => `<option value="${escapeHtml(t.id)}">${escapeHtml(t.name)}</option>`)
        .join("");
    }
    $("newDeckTitleInput").value = "";
    $("createDeckModal").classList.remove("hidden");
    $("newDeckTitleInput").focus();
  };

  const closeModal = () => $("createDeckModal")?.classList.add("hidden");

  $("openCreateDeckModalBtn")?.addEventListener("click", openModal);
  $("closeCreateDeckModalBtn")?.addEventListener("click", closeModal);
  $("cancelCreateDeckBtn")?.addEventListener("click", closeModal);

  $("confirmCreateDeckBtn")?.addEventListener("click", async () => {
    const title = $("newDeckTitleInput").value.trim() || "새 프레젠테이션";
    const tmpl = $("newDeckTemplateSelect").value;
    const theme = $("newDeckThemeSelect").value || "copilot-luminous";
    try {
      const payload =
        tmpl === "sample-fdai-keynote"
          ? { title, sourceDeckId: "sample-fdai-keynote" }
          : { title, template: tmpl, theme };
      const res = await api.createDeck(payload);
      closeModal();
      await callbacks.onRefreshDecks();
      await callbacks.onOpenDeck(res.deck.id);
      showToast(`"${title}" 덱을 생성했습니다.`);
    } catch (err) {
      showToast(`생성 실패: ${err.message}`);
    }
  });

  $("homeImportPptxBtn")?.addEventListener("click", () => $("homeImportPptxInput")?.click());
  $("homeImportPptxInput")?.addEventListener("change", async (e) => {
    const file = e.target.files?.[0];
    e.target.value = "";
    if (!file) return;
    showToast(`"${file.name}" 가져오는 중...`);
    try {
      const res = await api.importDeckPptx(file);
      if (res.stylePack) state.customThemesById.set(res.stylePack.id, res.stylePack);
      if (res.themes) state.themes = res.themes;
      await callbacks.onRefreshDecks();
      await callbacks.onOpenDeck(res.deck.id);
      showToast(`"${res.deck.ir.meta.title}" (${res.importReport.slidesImported}장) 가져오기 완료`);
    } catch (err) {
      showToast(`가져오기 실패: ${err.message}`);
    }
  });
}
