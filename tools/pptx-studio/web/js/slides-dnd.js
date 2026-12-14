/**
 * Tactile pointer-based Drag-and-Drop controller for the left slide navigator.
 * Renders a lifted live-thumbnail ghost, drop insertion guide, parting card shifts,
 * auto-scrolling near rail edges, and clean Escape cancellation.
 */

const DRAG_THRESHOLD_PX = 5;
const AUTOSCROLL_ZONE_PX = 48;
const AUTOSCROLL_MAX_STEP = 11;

export function createSlideDndController({ getListEl, getScrollEl, onReorder }) {
  let drag = null;
  let suppressClickUntil = 0;

  function isClickSuppressed() {
    return performance.now() < suppressClickUntil;
  }

  function isDragging() {
    return Boolean(drag?.active);
  }

  function clearPartingClasses(listEl) {
    if (!listEl) return;
    listEl.querySelectorAll(".slide-nav-item").forEach((el) => {
      el.classList.remove("is-shift-up", "is-shift-down", "is-drag-origin");
    });
  }

  function ensureDropIndicator(listEl) {
    let ind = listEl.querySelector(".slide-drop-indicator");
    if (!ind) {
      ind = document.createElement("div");
      ind.className = "slide-drop-indicator hidden";
      ind.innerHTML = `<span class="slide-drop-dot"></span><span class="slide-drop-pill" id="slideDropPill"></span><span class="slide-drop-dot"></span>`;
      listEl.appendChild(ind);
    }
    return ind;
  }

  function computeTargetSlot(listEl, clientY) {
    const items = [...listEl.querySelectorAll(".slide-nav-item")];
    for (let i = 0; i < items.length; i += 1) {
      const rect = items[i].getBoundingClientRect();
      if (clientY < rect.top + rect.height / 2) {
        return i;
      }
    }
    return items.length;
  }

  function resolveDestinationIndex(fromIdx, targetSlot) {
    if (targetSlot === fromIdx || targetSlot === fromIdx + 1) return fromIdx;
    return targetSlot > fromIdx ? targetSlot - 1 : targetSlot;
  }

  function updateDropVisuals(clientY) {
    if (!drag || !drag.active) return;
    const listEl = getListEl();
    if (!listEl) return;

    const targetSlot = computeTargetSlot(listEl, clientY);
    drag.targetSlot = targetSlot;

    const destIdx = resolveDestinationIndex(drag.fromIdx, targetSlot);
    const isNoOp = destIdx === drag.fromIdx;

    if (drag.badgeEl) {
      const fromLabel = String(drag.fromIdx + 1).padStart(2, "0");
      const destLabel = String(destIdx + 1).padStart(2, "0");
      drag.badgeEl.textContent = isNoOp ? `현재 위치 #${fromLabel}` : `#${fromLabel} → #${destLabel}`;
      drag.badgeEl.classList.toggle("is-moving", !isNoOp);
    }

    const indicator = drag.indicatorEl;
    const items = [...listEl.querySelectorAll(".slide-nav-item")];
    items.forEach((el, i) => {
      el.classList.remove("is-shift-up", "is-shift-down");
      if (isNoOp || i === drag.fromIdx) return;
      if (i === targetSlot - 1) el.classList.add("is-shift-up");
      if (i === targetSlot) el.classList.add("is-shift-down");
    });

    if (!indicator) return;
    if (isNoOp) {
      indicator.classList.add("hidden");
      return;
    }

    const slotEl = listEl.querySelector(`.slide-insert-slot[data-insert-idx="${targetSlot}"]`);
    let topPx = 0;
    if (slotEl) {
      topPx = slotEl.offsetTop + slotEl.offsetHeight / 2;
    } else if (items.length > 0) {
      const last = items[items.length - 1];
      topPx = targetSlot === 0 ? items[0].offsetTop : last.offsetTop + last.offsetHeight + 4;
    }
    indicator.style.top = `${Math.round(topPx)}px`;
    const pill = indicator.querySelector(".slide-drop-pill");
    if (pill) pill.textContent = `${destIdx + 1}번 위치`;
    indicator.classList.remove("hidden");
  }

  function updateGhostTransform(clientX, clientY) {
    if (!drag || !drag.ghostEl) return;
    const x = clientX - drag.offsetX;
    const y = clientY - drag.offsetY;
    const deltaX = Math.max(-24, Math.min(24, clientX - drag.startX));
    const tiltDeg = Math.max(-2.4, Math.min(2.4, -1.1 + deltaX * 0.045));
    drag.ghostEl.style.transform = `translate3d(${Math.round(x)}px, ${Math.round(y)}px, 0) scale(1.035) rotate(${tiltDeg.toFixed(2)}deg)`;
  }

  function tickAutoScroll() {
    if (!drag || !drag.active) return;
    const scrollEl = getScrollEl();
    if (scrollEl) {
      const rect = scrollEl.getBoundingClientRect();
      let dy = 0;
      if (drag.lastClientY < rect.top + AUTOSCROLL_ZONE_PX) {
        const ratio = Math.min(1, (rect.top + AUTOSCROLL_ZONE_PX - drag.lastClientY) / AUTOSCROLL_ZONE_PX);
        dy = -Math.ceil(ratio * AUTOSCROLL_MAX_STEP);
      } else if (drag.lastClientY > rect.bottom - AUTOSCROLL_ZONE_PX) {
        const ratio = Math.min(1, (drag.lastClientY - (rect.bottom - AUTOSCROLL_ZONE_PX)) / AUTOSCROLL_ZONE_PX);
        dy = Math.ceil(ratio * AUTOSCROLL_MAX_STEP);
      }
      if (dy !== 0) {
        scrollEl.scrollTop += dy;
        updateDropVisuals(drag.lastClientY);
      }
    }
    drag.rafId = requestAnimationFrame(tickAutoScroll);
  }

  function activateDrag(e) {
    const listEl = getListEl();
    if (!drag || !listEl) return;
    drag.active = true;

    const itemEl = drag.itemEl;
    const rect = itemEl.getBoundingClientRect();
    drag.offsetX = drag.startX - rect.left;
    drag.offsetY = drag.startY - rect.top;

    // Build lifted floating ghost preserving the scaled 16:9 thumbnail
    const ghost = itemEl.cloneNode(true);
    ghost.className = "slide-nav-item slide-drag-ghost";
    ghost.style.width = `${rect.width}px`;
    ghost.style.height = `${rect.height}px`;
    ghost.setAttribute("aria-hidden", "true");

    const badge = document.createElement("div");
    badge.className = "slide-drag-badge";
    badge.textContent = `현재 위치 #${String(drag.fromIdx + 1).padStart(2, "0")}`;
    ghost.appendChild(badge);

    document.body.appendChild(ghost);
    drag.ghostEl = ghost;
    drag.badgeEl = badge;

    itemEl.classList.add("is-drag-origin");
    listEl.classList.add("is-reordering");
    document.body.classList.add("slide-dragging");

    drag.indicatorEl = ensureDropIndicator(listEl);
    updateGhostTransform(e.clientX, e.clientY);
    updateDropVisuals(e.clientY);
    drag.rafId = requestAnimationFrame(tickAutoScroll);
  }

  function cleanup() {
    if (!drag) return;
    if (drag.rafId) cancelAnimationFrame(drag.rafId);
    drag.ghostEl?.remove();
    const listEl = getListEl();
    if (listEl) {
      listEl.classList.remove("is-reordering");
      clearPartingClasses(listEl);
      listEl.querySelector(".slide-drop-indicator")?.classList.add("hidden");
    }
    document.body.classList.remove("slide-dragging");
    window.removeEventListener("pointermove", onPointerMove);
    window.removeEventListener("pointerup", onPointerUp);
    window.removeEventListener("pointercancel", onPointerCancel);
    window.removeEventListener("keydown", onKeyDown, true);
    window.removeEventListener("blur", onPointerCancel);
    drag = null;
  }

  function onPointerMove(e) {
    if (!drag || e.pointerId !== drag.pointerId) return;
    drag.lastClientX = e.clientX;
    drag.lastClientY = e.clientY;
    if (!drag.active) {
      const dist = Math.hypot(e.clientX - drag.startX, e.clientY - drag.startY);
      if (dist < DRAG_THRESHOLD_PX) return;
      activateDrag(e);
    }
    e.preventDefault();
    updateGhostTransform(e.clientX, e.clientY);
    updateDropVisuals(e.clientY);
  }

  function onPointerUp(e) {
    if (!drag || e.pointerId !== drag.pointerId) return;
    const wasActive = drag.active;
    const fromIdx = drag.fromIdx;
    const targetSlot = drag.targetSlot;
    cleanup();
    if (!wasActive) return;

    suppressClickUntil = performance.now() + 90;
    const destIdx = resolveDestinationIndex(fromIdx, targetSlot);
    if (destIdx !== fromIdx) {
      onReorder(fromIdx, destIdx);
    }
  }

  function onPointerCancel() {
    if (!drag) return;
    const wasActive = drag.active;
    cleanup();
    if (wasActive) suppressClickUntil = performance.now() + 90;
  }

  function onKeyDown(e) {
    if (e.key === "Escape" && drag?.active) {
      e.preventDefault();
      e.stopPropagation();
      cleanup();
      suppressClickUntil = performance.now() + 90;
    }
  }

  function handlePointerDown(e, itemEl, fromIdx) {
    if (e.button !== 0) return;
    if (e.target.closest("button, a, input, select")) return;
    cleanup();
    drag = {
      pointerId: e.pointerId,
      itemEl,
      fromIdx,
      targetSlot: fromIdx,
      startX: e.clientX,
      startY: e.clientY,
      lastClientX: e.clientX,
      lastClientY: e.clientY,
      offsetX: 0,
      offsetY: 0,
      active: false,
      ghostEl: null,
      badgeEl: null,
      indicatorEl: null,
      rafId: 0,
    };
    window.addEventListener("pointermove", onPointerMove, { passive: false });
    window.addEventListener("pointerup", onPointerUp);
    window.addEventListener("pointercancel", onPointerCancel);
    window.addEventListener("keydown", onKeyDown, true);
    window.addEventListener("blur", onPointerCancel);
  }

  return {
    handlePointerDown,
    isClickSuppressed,
    isDragging,
    cancel: cleanup,
  };
}
