/** Bounded Undo/Redo snapshot stack for Slide IR editing with smart typing chunking. */
import { $, showToast, state } from "./state.js";

const MAX_STACK = 60;
const TYPING_COALESCE_MS = 850;
let undoStack = [];
let redoStack = [];
let lastTypingKey = null;
let lastTypingAt = 0;

export function updateUndoButtons() {
  const uBtn = $("undoBtn");
  const rBtn = $("redoBtn");
  if (uBtn) {
    uBtn.disabled = undoStack.length === 0;
    uBtn.title = undoStack.length > 0 ? `실행 취소 (Ctrl+Z · ${undoStack.length})` : "실행 취소 (Ctrl+Z)";
  }
  if (rBtn) {
    rBtn.disabled = redoStack.length === 0;
    rBtn.title = redoStack.length > 0 ? `다시 실행 (Ctrl+Shift+Z · ${redoStack.length})` : "다시 실행 (Ctrl+Shift+Z)";
  }
}

export function clearUndoHistory() {
  undoStack = [];
  redoStack = [];
  lastTypingKey = null;
  lastTypingAt = 0;
  updateUndoButtons();
}

export function resetTypingUndoGroup() {
  lastTypingKey = null;
  lastTypingAt = 0;
}

export function pushUndoSnapshot() {
  if (!state.ir) return;
  lastTypingKey = null;
  lastTypingAt = 0;
  const snap = JSON.stringify({
    ir: state.ir,
    activeSlideIndex: state.activeSlideIndex,
    selectedPrimId: state.selectedElement?.primId ?? null,
  });
  if (undoStack.length > 0 && undoStack[undoStack.length - 1] === snap) return;
  undoStack.push(snap);
  if (undoStack.length > MAX_STACK) undoStack.shift();
  redoStack = [];
  updateUndoButtons();
}

/**
 * Push a snapshot before the first keystroke of a typing burst (or after an idle pause / field switch).
 */
export function pushTypingSnapshot(fieldKey) {
  if (!state.ir) return;
  const now = Date.now();
  if (lastTypingKey === fieldKey && now - lastTypingAt < TYPING_COALESCE_MS) {
    lastTypingAt = now;
    return;
  }
  const snap = JSON.stringify({
    ir: state.ir,
    activeSlideIndex: state.activeSlideIndex,
    selectedPrimId: state.selectedElement?.primId ?? null,
  });
  if (undoStack.length === 0 || undoStack[undoStack.length - 1] !== snap) {
    undoStack.push(snap);
    if (undoStack.length > MAX_STACK) undoStack.shift();
    redoStack = [];
    updateUndoButtons();
  }
  lastTypingKey = fieldKey;
  lastTypingAt = now;
}

function applyRestoredSnapshot(snapObj, onRestored, label) {
  state.ir = snapObj.ir;
  state.activeSlideIndex = Math.min(snapObj.activeSlideIndex ?? 0, Math.max(0, (state.ir.slides?.length ?? 1) - 1));
  if ($("deckTitleInput")) {
    $("deckTitleInput").value = state.ir.meta?.title ?? "Untitled Deck";
  }
  if (!snapObj.selectedPrimId) {
    state.selectedElement = null;
  } else if (state.selectedElement && state.selectedElement.primId !== snapObj.selectedPrimId) {
    state.selectedElement = null;
  }
  resetTypingUndoGroup();
  updateUndoButtons();
  onRestored?.({ keepSelection: Boolean(state.selectedElement) });
  if (label) showToast(label);
}

export function performUndo(onRestored) {
  if (undoStack.length === 0 || !state.ir) return false;
  redoStack.push(
    JSON.stringify({
      ir: state.ir,
      activeSlideIndex: state.activeSlideIndex,
      selectedPrimId: state.selectedElement?.primId ?? null,
    }),
  );
  const prev = JSON.parse(undoStack.pop());
  applyRestoredSnapshot(prev, onRestored, "실행 취소됨");
  return true;
}

export function performRedo(onRestored) {
  if (redoStack.length === 0 || !state.ir) return false;
  undoStack.push(
    JSON.stringify({
      ir: state.ir,
      activeSlideIndex: state.activeSlideIndex,
      selectedPrimId: state.selectedElement?.primId ?? null,
    }),
  );
  const next = JSON.parse(redoStack.pop());
  applyRestoredSnapshot(next, onRestored, "다시 실행됨");
  return true;
}
