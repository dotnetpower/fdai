/**
 * Phase 3 Interactive Motion Gantt Timeline & Morph Key Matcher:
 * - Drag bars horizontally to adjust delayMs (20ms snap, atomic Undo)
 * - Drag right handle to resize durMs (150..2400ms)
 * - Playhead scrubber (0..2400ms) + Stagger presets (80ms, 140ms, simultaneous, reverse, reset)
 * - Morph transition key matching badge between current & previous slide
 */
import { selectElementByPrimId } from "./selection.js";
import { $, escapeHtml, showToast, state } from "./state.js";
import { pushUndoSnapshot } from "./undo.js";

let playheadMs = 0;

function ensureMotionByName(slide, name, fallback) {
  slide.motionOverrides = {
    ...(slide.motionOverrides ?? {}),
    disabled: false,
    byName: { ...(slide.motionOverrides?.byName ?? {}) },
  };
  const cur = slide.motionOverrides.byName[name] ?? {
    preset: fallback.preset ?? "fade-glide",
    delayMs: Number(fallback.delayMs ?? 120),
    durMs: Number(fallback.durMs ?? 450),
  };
  slide.motionOverrides.byName[name] = cur;
  return cur;
}

function collectMorphMatches(slideIdx) {
  const curSummary = state.lastMotionSummary?.[slideIdx];
  const prevSummary = slideIdx > 0 ? state.lastMotionSummary?.[slideIdx - 1] : null;
  if (!curSummary || !prevSummary) return [];
  const prevKeys = new Set([
    ...(Array.isArray(prevSummary.morphKeys) ? prevSummary.morphKeys : []),
    ...(prevSummary.items ?? []).map((it) => it.morphKey).filter(Boolean),
  ]);
  if (prevKeys.size === 0) return [];
  const curKeys = new Set([
    ...(Array.isArray(curSummary.morphKeys) ? curSummary.morphKeys : []),
    ...(curSummary.items ?? []).map((it) => it.morphKey).filter(Boolean),
  ]);
  return [...curKeys].filter((k) => prevKeys.has(k));
}

function applyStaggerPreset(slide, items, mode, callbacks) {
  if (!slide || items.length === 0) return;
  pushUndoSnapshot();
  if (mode === "reset") {
    delete slide.motionOverrides;
    callbacks.onDeckMutated({ forceSync: true });
    showToast("슬라이드 모션 타이밍을 기본값으로 초기화했습니다.");
    return;
  }
  slide.motionOverrides = { disabled: false, byName: {} };
  const ordered = mode === "reverse" ? [...items].reverse() : items;
  ordered.forEach((it, idx) => {
    const delayMs = mode === "sync" ? 60 : idx * (mode === "fast" ? 80 : 140);
    slide.motionOverrides.byName[it.name] = {
      preset: it.preset && it.preset !== "none" ? it.preset : "fade-glide",
      delayMs,
      durMs: Math.max(180, Number(it.durMs ?? 420)),
    };
  });
  callbacks.onDeckMutated({ forceSync: true });
  showToast(`모션 스태거 프리셋 적용 (${mode})`);
}

export function renderInteractiveMotionGantt(slide, callbacks) {
  const summary = state.lastMotionSummary?.[state.activeSlideIndex];
  const items = summary?.items ?? [];
  const disabled = Boolean(slide?.motionOverrides?.disabled);

  const toggleEl = $("slideMotionEnabledToggle");
  if (toggleEl) toggleEl.checked = !disabled;
  const countChip = $("slideMotionCountChip");
  if (countChip) countChip.textContent = disabled ? "꺼짐" : `${items.length}개`;

  const listEl = $("slideMotionTimeline");
  if (!listEl) return;

  const morphMatches = collectMorphMatches(state.activeSlideIndex);
  const morphHtml =
    morphMatches.length > 0
      ? `<div class="rp-morph-badge"><span class="rp-dot ok"></span>이전 장표와 Morph 키 ${morphMatches.length}개 매칭됨</div>`
      : "";

  if (disabled) {
    listEl.innerHTML = `${morphHtml}<div class="timeline-empty">이 슬라이드의 요소 진입 모션이 꺼져 있습니다.</div>`;
    return;
  }
  if (items.length === 0) {
    listEl.innerHTML = `${morphHtml}<div class="timeline-empty">적용된 요소 애니메이션이 없습니다. 요소를 클릭해 모션을 추가할 수 있습니다.</div>`;
    return;
  }

  const maxEnd = Math.max(1200, ...items.map((it) => (it.delayMs ?? 0) + (it.durMs ?? 450) + 120));
  const headPct = Math.max(0, Math.min(100, (playheadMs / maxEnd) * 100));

  listEl.innerHTML = `${morphHtml}
    <div class="rp-gantt-head">
      <div class="rp-gantt-presets">
        <button class="mini-pill-btn" type="button" data-gantt-stagger="fast">순차 80ms</button>
        <button class="mini-pill-btn" type="button" data-gantt-stagger="med">순차 140ms</button>
        <button class="mini-pill-btn" type="button" data-gantt-stagger="sync">동시</button>
        <button class="mini-pill-btn" type="button" data-gantt-stagger="reverse">역순</button>
        <button class="mini-pill-btn" type="button" data-gantt-stagger="reset">초기화</button>
      </div>
    </div>
    <div class="slider-row">
      <span class="slider-label">플레이헤드</span>
      <input id="rpGanttPlayheadRange" type="range" min="0" max="${maxEnd}" step="20" value="${Math.min(playheadMs, maxEnd)}" aria-label="모션 타임라인 플레이헤드"/>
      <span class="slider-val" id="rpGanttPlayheadVal">${Math.min(playheadMs, maxEnd)}ms</span>
    </div>
    <div class="rp-gantt-ruler">
      <span>0ms</span><span>${Math.round(maxEnd * 0.5)}ms</span><span>${maxEnd}ms</span>
    </div>
    <div class="rp-gantt-wrap" id="rpGanttTracks">
      <div class="rp-gantt-playhead" id="rpGanttPlayheadLine" style="left:${headPct}%"></div>
      ${items
        .map((it, idx) => {
          const delay = Number(it.delayMs ?? 0);
          const dur = Number(it.durMs ?? 450);
          const leftPct = Math.min(90, (delay / maxEnd) * 100);
          const widthPct = Math.max(8, Math.min(100 - leftPct, (dur / maxEnd) * 100));
          const presetLabel = it.preset === "fade-glide" ? "Glide" : it.preset === "zoom-in" ? "Zoom" : "Fade";
          return `<div class="rp-gantt-row" data-gantt-idx="${idx}" data-timeline-prim="${escapeHtml(it.primId)}">
            <div class="timeline-row-top">
              <button class="rp-crumb-btn" type="button" data-gantt-select="${escapeHtml(it.primId)}">${escapeHtml(it.name)}</button>
              <span class="timeline-meta" data-gantt-meta="${idx}">${presetLabel} · ${delay}ms / ${dur}ms</span>
            </div>
            <div class="rp-gantt-track" data-gantt-track="${idx}">
              <div class="rp-gantt-bar" data-gantt-drag="${idx}" style="left:${leftPct}%;width:${widthPct}%;" title="드래그하여 시작 지연(delayMs) 조절">
                <span class="rp-gantt-resize" data-gantt-resize="${idx}" title="우측 핸들 드래그로 길이(durMs) 조절"></span>
              </div>
            </div>
          </div>`;
        })
        .join("")}
    </div>`;

  listEl.querySelectorAll("[data-gantt-stagger]").forEach((btn) => {
    btn.addEventListener("click", () => applyStaggerPreset(slide, items, btn.dataset.ganttStagger, callbacks));
  });

  const playheadInput = listEl.querySelector("#rpGanttPlayheadRange");
  playheadInput?.addEventListener("input", (e) => {
    playheadMs = Number(e.target.value) || 0;
    const valEl = listEl.querySelector("#rpGanttPlayheadVal");
    const lineEl = listEl.querySelector("#rpGanttPlayheadLine");
    if (valEl) valEl.textContent = `${playheadMs}ms`;
    if (lineEl) lineEl.style.left = `${Math.min(100, (playheadMs / maxEnd) * 100)}%`;
  });

  listEl.querySelectorAll("[data-gantt-select]").forEach((btn) => {
    btn.addEventListener("click", () => selectElementByPrimId(btn.dataset.ganttSelect, callbacks));
  });

  // Drag-scrub delayMs & resize durMs
  listEl.querySelectorAll("[data-gantt-drag]").forEach((bar) => {
    bar.addEventListener("pointerdown", (e) => {
      const idx = Number(bar.dataset.ganttDrag);
      const item = items[idx];
      const track = listEl.querySelector(`[data-gantt-track="${idx}"]`);
      if (!item || !track) return;
      const isResize = Boolean(e.target.closest("[data-gantt-resize]"));
      e.preventDefault();
      const rect = track.getBoundingClientRect();
      const startX = e.clientX;
      const origDelay = Number(item.delayMs ?? 0);
      const origDur = Number(item.durMs ?? 450);
      let pushed = false;

      const onMove = (ev) => {
        const dxRatio = (ev.clientX - startX) / Math.max(80, rect.width);
        const deltaMs = Math.round((dxRatio * maxEnd) / 20) * 20;
        if (!pushed && Math.abs(deltaMs) >= 20) {
          pushUndoSnapshot();
          pushed = true;
        }
        const ov = ensureMotionByName(slide, item.name, item);
        if (isResize) {
          ov.durMs = Math.max(160, Math.min(2400, origDur + deltaMs));
        } else {
          ov.delayMs = Math.max(0, Math.min(3000, origDelay + deltaMs));
        }
        item.delayMs = ov.delayMs;
        item.durMs = ov.durMs;
        const lPct = Math.min(90, (ov.delayMs / maxEnd) * 100);
        const wPct = Math.max(8, Math.min(100 - lPct, (ov.durMs / maxEnd) * 100));
        bar.style.left = `${lPct}%`;
        bar.style.width = `${wPct}%`;
        const meta = listEl.querySelector(`[data-gantt-meta="${idx}"]`);
        if (meta) meta.textContent = `${ov.preset} · ${ov.delayMs}ms / ${ov.durMs}ms`;
      };

      const onUp = () => {
        window.removeEventListener("pointermove", onMove);
        window.removeEventListener("pointerup", onUp);
        if (pushed) callbacks.onDeckMutated({ keepSelection: true });
      };
      window.addEventListener("pointermove", onMove);
      window.addEventListener("pointerup", onUp);
    });
  });
}
