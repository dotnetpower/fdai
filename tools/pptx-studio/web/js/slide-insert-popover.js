/**
 * Visual Slide Archetype Insert Popover.
 * Opens near a between-slide '+' slot or the left panel header '+ 삽입' button,
 * letting users insert any of the 12 archetypes at an exact slide index.
 */
import { ARCHETYPE_KEYS, ARCHETYPE_META, renderArchetypeSvg } from "./archetype-meta.js";
import { escapeHtml } from "./state.js";

let popoverEl = null;
let activeHandler = null;
let outsideClickBound = false;

function ensurePopoverEl() {
  if (popoverEl) return popoverEl;
  const el = document.createElement("div");
  el.id = "slideInsertPopover";
  el.className = "slide-insert-popover hidden";
  el.setAttribute("role", "dialog");
  el.setAttribute("aria-label", "슬라이드 삽입 아키타입 선택");

  const cardsHtml = ARCHETYPE_KEYS.map((key) => {
    const info = ARCHETYPE_META[key];
    return `<button class="insert-arch-card" type="button" data-insert-arch="${escapeHtml(key)}">
      <div class="insert-arch-wire">${renderArchetypeSvg(key)}</div>
      <div class="insert-arch-body">
        <div class="insert-arch-top">
          <span class="insert-arch-label">${escapeHtml(info.label)}</span>
          <span class="insert-arch-cat">${escapeHtml(info.category)}</span>
        </div>
        <div class="insert-arch-desc">${escapeHtml(info.desc)}</div>
      </div>
    </button>`;
  }).join("");

  const cats = ["전체", ...new Set(ARCHETYPE_KEYS.map((k) => ARCHETYPE_META[k]?.category).filter(Boolean))];
  const catButtons = cats
    .map((c, idx) => `<button type="button" class="insert-cat-pill${idx === 0 ? " active" : ""}" data-cat-filter="${escapeHtml(c)}" style="padding:3px 9px;border-radius:999px;border:1px solid #CBD5E1;background:${idx === 0 ? "#0F172A" : "transparent"};color:${idx === 0 ? "#FFFFFF" : "inherit"};font-size:11px;cursor:pointer;">${escapeHtml(c)}</button>`)
    .join("");

  el.innerHTML = `<div class="insert-popover-head">
      <div>
        <div class="insert-popover-title" id="insertPopoverTitle">슬라이드 삽입 (${ARCHETYPE_KEYS.length}종)</div>
        <div class="insert-popover-sub">원하는 레이아웃 아키타입을 카테고리별로 선택하면 해당 위치에 즉시 삽입됩니다.</div>
      </div>
      <button class="mini-icon-btn" id="closeInsertPopoverBtn" type="button" aria-label="닫기">✕</button>
    </div>
    <div class="insert-cat-bar" style="display:flex;flex-wrap:wrap;gap:6px;padding:6px 12px 10px;">${catButtons}</div>
    <div class="insert-arch-grid">${cardsHtml}</div>`;

  el.addEventListener("click", (e) => {
    if (e.target.closest("#closeInsertPopoverBtn")) {
      closeSlideInsertPopover();
      return;
    }
    const catBtn = e.target.closest("button[data-cat-filter]");
    if (catBtn) {
      const cat = catBtn.dataset.catFilter;
      el.querySelectorAll("button[data-cat-filter]").forEach((b) => {
        const on = b === catBtn;
        b.style.background = on ? "#0F172A" : "transparent";
        b.style.color = on ? "#FFFFFF" : "inherit";
      });
      el.querySelectorAll("button[data-insert-arch]").forEach((card) => {
        const info = ARCHETYPE_META[card.dataset.insertArch];
        card.style.display = cat === "전체" || info?.category === cat ? "" : "none";
      });
      return;
    }
    const card = e.target.closest("button[data-insert-arch]");
    if (!card) return;
    const arch = card.dataset.insertArch;
    const handler = activeHandler;
    closeSlideInsertPopover();
    if (handler && arch) handler(arch);
  });

  document.body.appendChild(el);
  popoverEl = el;

  if (!outsideClickBound) {
    outsideClickBound = true;
    document.addEventListener("pointerdown", (e) => {
      if (!popoverEl || popoverEl.classList.contains("hidden")) return;
      if (popoverEl.contains(e.target)) return;
      if (e.target.closest(".slide-insert-btn, #insertSlideHeaderBtn")) return;
      closeSlideInsertPopover();
    });
    window.addEventListener("keydown", (e) => {
      if (e.key === "Escape" && popoverEl && !popoverEl.classList.contains("hidden")) {
        e.preventDefault();
        closeSlideInsertPopover();
      }
    });
  }

  return popoverEl;
}

export function isSlideInsertPopoverOpen() {
  return Boolean(popoverEl && !popoverEl.classList.contains("hidden"));
}

export function closeSlideInsertPopover() {
  if (!popoverEl) return;
  popoverEl.classList.add("hidden");
  activeHandler = null;
}

export function openSlideInsertPopover({ anchorEl, insertIdx, totalSlides, onSelectArchetype }) {
  const el = ensurePopoverEl();
  activeHandler = onSelectArchetype;

  const titleEl = el.querySelector("#insertPopoverTitle");
  if (titleEl) {
    if (insertIdx <= 0) {
      titleEl.textContent = "맨 앞 (1번 위치)에 슬라이드 삽입";
    } else if (insertIdx >= totalSlides) {
      titleEl.textContent = `맨 끝 (${insertIdx + 1}번 위치)에 슬라이드 삽입`;
    } else {
      titleEl.textContent = `${insertIdx + 1}번 위치에 슬라이드 삽입`;
    }
  }

  el.classList.remove("hidden");

  // Position smoothly right outside the left panel edge so thumbnails stay unobstructed
  const margin = 12;
  const rect = anchorEl?.getBoundingClientRect();
  const leftPanelRect = document.getElementById("leftPanel")?.getBoundingClientRect();
  const popW = Math.min(488, window.innerWidth - margin * 2);
  el.style.width = `${popW}px`;
  const popH = el.offsetHeight || 420;

  let left = leftPanelRect ? leftPanelRect.right + 12 : (rect ? rect.right + 12 : 260);
  if (left + popW > window.innerWidth - margin) {
    left = Math.max(margin, window.innerWidth - popW - margin);
  }
  let top = rect ? rect.top - 28 : 72;
  if (top + popH > window.innerHeight - margin) {
    top = Math.max(margin, window.innerHeight - popH - margin);
  }
  top = Math.max(margin, top);

  el.style.left = `${Math.round(left)}px`;
  el.style.top = `${Math.round(top)}px`;
}
