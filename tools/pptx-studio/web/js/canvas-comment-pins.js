/** Interactive Canvas Comment Pins synced with slide.comments[] and native OOXML PowerPoint comments. */
import { api } from "./api.js";
import { getStageDimensions } from "./stage.js";
import { $, escapeHtml, showToast, state } from "./state.js";
import { pushUndoSnapshot } from "./undo.js";

const PX_PER_IN = 115.2;
let pinModeActive = false;

function getActiveSlide() {
  return state.ir?.slides?.[state.activeSlideIndex] ?? null;
}

function ensurePinLayer() {
  const board = $("canvasStageBoard");
  if (!board) return null;
  let layer = document.getElementById("psCommentPinLayer");
  if (!layer) {
    layer = document.createElement("div");
    layer.id = "psCommentPinLayer";
    layer.className = "ps-comment-pin-layer";
    board.appendChild(layer);
  }
  return layer;
}

function closePopover() {
  document.getElementById("psCommentPopover")?.remove();
}

function openPinThreadPopover(comment, idx, anchorEvent) {
  closePopover();
  const pop = document.createElement("div");
  pop.id = "psCommentPopover";
  pop.style.cssText = "position:fixed;z-index:9850;width:300px;background:#0F172A;color:#F8FAFC;border:1px solid #334155;border-radius:12px;padding:12px;box-shadow:0 20px 50px rgba(0,0,0,0.45);font-family:Pretendard,sans-serif;font-size:12px;";
  const left = Math.min(window.innerWidth - 320, Math.max(12, anchorEvent.clientX + 12));
  const top = Math.min(window.innerHeight - 280, Math.max(12, anchorEvent.clientY - 20));
  pop.style.left = `${left}px`;
  pop.style.top = `${top}px`;

  const repliesHtml = (comment.replies ?? []).map((r) =>
    `<div style="margin-top:6px;padding:6px 8px;background:#1E293B;border-radius:6px;">
      <div style="font-size:11px;color:#94A3B8;font-weight:600;">${escapeHtml(r.author || "Reviewer")}</div>
      <div style="color:#E2E8F0;margin-top:2px;">${escapeHtml(r.text || "")}</div>
    </div>`,
  ).join("");

  pop.innerHTML = `<div style="display:flex;justify-content:space-between;align-items:center;margin-bottom:8px;">
    <strong>#${escapeHtml(idx + 1)} · ${escapeHtml(comment.author || "Reviewer")}</strong>
    <button type="button" id="psCmtClose" style="background:transparent;border:0;color:#94A3B8;cursor:pointer;font-size:14px;">✕</button>
  </div>
  <div style="color:#F8FAFC;line-height:1.5;margin-bottom:8px;white-space:pre-wrap;">${escapeHtml(comment.text || "")}</div>
  <div style="font-size:10.5px;color:#64748B;margin-bottom:8px;">좌표 (${Number(comment.x ?? 1).toFixed(2)}", ${Number(comment.y ?? 1).toFixed(2)}") · ${comment.resolved ? "해결됨" : "열림"}</div>
  ${repliesHtml}
  <div style="display:flex;gap:6px;margin-top:10px;">
    <input id="psCmtReplyInput" type="text" placeholder="답글 입력..." style="flex:1;padding:6px 8px;border-radius:6px;border:1px solid #334155;background:#1E293B;color:#F8FAFC;font-size:12px;"/>
    <button type="button" id="psCmtReplyBtn" style="padding:6px 10px;border-radius:6px;border:0;background:#2563EB;color:#FFFFFF;cursor:pointer;font-weight:600;">답글</button>
  </div>
  <div style="display:flex;gap:6px;margin-top:8px;justify-content:flex-end;">
    <button type="button" id="psCmtResolveBtn" style="padding:5px 10px;border-radius:6px;border:1px solid #334155;background:${comment.resolved ? "#334155" : "#059669"};color:#FFFFFF;cursor:pointer;font-size:11px;">${comment.resolved ? "다시 열기" : "해결 표시"}</button>
    <button type="button" id="psCmtDeleteBtn" style="padding:5px 10px;border-radius:6px;border:1px solid #7F1D1D;background:#991B1B;color:#FFFFFF;cursor:pointer;font-size:11px;">삭제</button>
  </div>`;

  document.body.appendChild(pop);
  pop.querySelector("#psCmtClose")?.addEventListener("click", closePopover);
  pop.querySelector("#psCmtReplyBtn")?.addEventListener("click", () => {
    const val = pop.querySelector("#psCmtReplyInput")?.value?.trim();
    if (!val) return;
    pushUndoSnapshot();
    if (!Array.isArray(comment.replies)) comment.replies = [];
    comment.replies.push({ author: "Operator", text: val, createdAt: new Date().toISOString() });
    window.dispatchEvent(new CustomEvent("fdai:deck-mutated", { detail: { forceSync: true, rerenderStage: false } }));
    renderCommentPins();
    openPinThreadPopover(comment, idx, anchorEvent);
  });
  pop.querySelector("#psCmtResolveBtn")?.addEventListener("click", () => {
    pushUndoSnapshot();
    comment.resolved = !comment.resolved;
    window.dispatchEvent(new CustomEvent("fdai:deck-mutated", { detail: { forceSync: true, rerenderStage: false } }));
    renderCommentPins();
    closePopover();
    showToast(comment.resolved ? "코멘트를 해결 처리했습니다." : "코멘트를 다시 열었습니다.");
  });
  pop.querySelector("#psCmtDeleteBtn")?.addEventListener("click", () => {
    const slide = getActiveSlide();
    if (!slide || !Array.isArray(slide.comments)) return;
    pushUndoSnapshot();
    slide.comments = slide.comments.filter((c) => c.id !== comment.id);
    window.dispatchEvent(new CustomEvent("fdai:deck-mutated", { detail: { forceSync: true, rerenderStage: false } }));
    renderCommentPins();
    closePopover();
    showToast("코멘트 핀을 삭제했습니다.");
  });
}

function openNewPinComposer(xIn, yIn, anchorEvent) {
  closePopover();
  const pop = document.createElement("div");
  pop.id = "psCommentPopover";
  pop.style.cssText = "position:fixed;z-index:9850;width:290px;background:#0F172A;color:#F8FAFC;border:1px solid #38BDF8;border-radius:12px;padding:12px;box-shadow:0 20px 50px rgba(0,0,0,0.45);font-family:Pretendard,sans-serif;font-size:12px;";
  pop.style.left = `${Math.min(window.innerWidth - 310, Math.max(12, anchorEvent.clientX + 10))}px`;
  pop.style.top = `${Math.min(window.innerHeight - 210, Math.max(12, anchorEvent.clientY + 10))}px`;
  pop.innerHTML = `<div style="display:flex;justify-content:space-between;align-items:center;margin-bottom:8px;">
    <strong>새 코멘트 핀 (${xIn.toFixed(2)}", ${yIn.toFixed(2)}")</strong>
    <button type="button" id="psNewCmtCancel" style="background:transparent;border:0;color:#94A3B8;cursor:pointer;">✕</button>
  </div>
  <textarea id="psNewCmtText" rows="3" placeholder="리뷰 코멘트 입력 (PPTX 내보내기 시 네이티브 코멘트로 포함)..." style="width:100%;padding:8px;border-radius:8px;border:1px solid #334155;background:#1E293B;color:#F8FAFC;resize:vertical;font-size:12px;box-sizing:border-box;"></textarea>
  <div style="display:flex;gap:6px;justify-content:flex-end;margin-top:8px;">
    <button type="button" id="psNewCmtSave" style="padding:6px 12px;border-radius:6px;border:0;background:#2563EB;color:#FFFFFF;cursor:pointer;font-weight:600;">핀 저장</button>
  </div>`;
  document.body.appendChild(pop);
  pop.querySelector("#psNewCmtText")?.focus();
  pop.querySelector("#psNewCmtCancel")?.addEventListener("click", closePopover);
  pop.querySelector("#psNewCmtSave")?.addEventListener("click", async () => {
    const text = pop.querySelector("#psNewCmtText")?.value?.trim();
    const slide = getActiveSlide();
    if (!text || !slide) return;
    pushUndoSnapshot();
    if (!Array.isArray(slide.comments)) slide.comments = [];
    const cmt = {
      id: `cmt-${Date.now()}-${Math.random().toString(36).slice(2, 5)}`,
      author: "Operator",
      x: Number(xIn.toFixed(3)),
      y: Number(yIn.toFixed(3)),
      text,
      resolved: false,
      createdAt: new Date().toISOString(),
      replies: [],
    };
    slide.comments.push(cmt);
    window.dispatchEvent(new CustomEvent("fdai:deck-mutated", { detail: { forceSync: true, rerenderStage: false } }));
    api.addComment({
      deckId: state.activeDeckId || "local",
      slideIndex: state.activeSlideIndex,
      author: cmt.author,
      text: cmt.text,
    }).catch(() => {});
    renderCommentPins();
    closePopover();
    showToast("코멘트 핀이 저장되었습니다 (PPTX 네이티브 코멘트 연동).");
  });
}

export function renderCommentPins() {
  const layer = ensurePinLayer();
  if (!layer) return;
  const slide = getActiveSlide();
  const comments = Array.isArray(slide?.comments) ? slide.comments : [];
  layer.innerHTML = "";
  comments.forEach((cmt, idx) => {
    const pin = document.createElement("button");
    pin.type = "button";
    pin.className = `ps-comment-pin${cmt.resolved ? " is-resolved" : ""}`;
    pin.dataset.commentId = cmt.id || String(idx);
    pin.textContent = String(idx + 1);
    pin.title = `${cmt.author || "Reviewer"}: ${cmt.text || ""}`;
    pin.style.left = `${(Number(cmt.x ?? 1) * PX_PER_IN).toFixed(1)}px`;
    pin.style.top = `${(Number(cmt.y ?? 1) * PX_PER_IN).toFixed(1)}px`;
    pin.addEventListener("click", (e) => {
      e.stopPropagation();
      openPinThreadPopover(cmt, idx, e);
    });
    layer.appendChild(pin);
  });
}

export function toggleCommentPinMode(force) {
  pinModeActive = typeof force === "boolean" ? force : !pinModeActive;
  document.body.classList.toggle("ps-comment-pin-mode", pinModeActive);
  renderCommentPins();
  showToast(pinModeActive ? "코멘트 핀 모드 켜짐: 캔버스를 클릭해 리뷰 핀을 추가하세요." : "코멘트 핀 모드 꺼짐");
  return pinModeActive;
}

export function initCanvasCommentPins() {
  window.addEventListener("fdai:toggle-comment-pins", (ev) => {
    toggleCommentPinMode(ev.detail?.active);
  });
  window.addEventListener("fdai:select-slide", () => {
    closePopover();
    setTimeout(renderCommentPins, 40);
  });
  window.addEventListener("fdai:deck-mutated", () => {
    setTimeout(renderCommentPins, 40);
  });

  document.addEventListener("click", (ev) => {
    if (!pinModeActive || state.view !== "editor") return;
    if (ev.target?.closest?.("#psCommentPopover, .ps-comment-pin")) return;
    const host = $("slideHost");
    const board = $("canvasStageBoard");
    if (!host || !board || !host.contains(ev.target)) return;
    const rect = board.getBoundingClientRect();
    const { wPx, hPx, wIn, hIn } = getStageDimensions();
    const scale = rect.width > 0 ? rect.width / (wPx || 1536) : 1;
    const xIn = Math.max(0.2, Math.min(wIn - 0.2, (ev.clientX - rect.left) / scale / PX_PER_IN));
    const yIn = Math.max(0.2, Math.min(hIn - 0.2, (ev.clientY - rect.top) / scale / PX_PER_IN));
    openNewPinComposer(xIn, yIn, ev);
  }, true);
}
