/** Bounded Undo/Redo snapshot stack for Slide IR editing. */
import { $, state } from "./state.js";

const MAX_STACK = 50;
let undoStack = [];
let redoStack = [];

export function updateUndoButtons() {
  const uBtn = $("undoBtn");
  const rBtn = $("redoBtn");
  if (uBtn) uBtn.disabled = undoStack.length === 0;
  if (rBtn) rBtn.disabled = redoStack.length === 0;
}

export function clearUndoHistory() {
  undoStack = [];
  redoStack = [];
  updateUndoButtons();
}

export function pushUndoSnapshot() {
  if (!state.ir) return;
  const snap = JSON.stringify({
    ir: state.ir,
    activeSlideIndex: state.activeSlideIndex,
  });
  if (undoStack.length > 0 && undoStack[undoStack.length - 1] === snap) return;
  undoStack.push(snap);
  if (undoStack.length > MAX_STACK) undoStack.shift();
  redoStack = [];
  updateUndoButtons();
}

export function performUndo(onRestored) {
  if (undoStack.length === 0 || !state.ir) return false;
  redoStack.push(JSON.stringify({ ir: state.ir, activeSlideIndex: state.activeSlideIndex }));
  const prev = JSON.parse(undoStack.pop());
  state.ir = prev.ir;
  state.activeSlideIndex = Math.min(prev.activeSlideIndex ?? 0, Math.max(0, (state.ir.slides?.length ?? 1) - 1));
  state.selectedElement = null;
  updateUndoButtons();
  onRestored?.();
  return true;
}

export function performRedo(onRestored) {
  if (redoStack.length === 0 || !state.ir) return false;
  undoStack.push(JSON.stringify({ ir: state.ir, activeSlideIndex: state.activeSlideIndex }));
  const next = JSON.parse(redoStack.pop());
  state.ir = next.ir;
  state.activeSlideIndex = Math.min(next.activeSlideIndex ?? 0, Math.max(0, (state.ir.slides?.length ?? 1) - 1));
  state.selectedElement = null;
  updateUndoButtons();
  onRestored?.();
  return true;
}
