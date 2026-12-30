// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

import { useEffect, useLayoutEffect, useRef, useState } from "preact/hooks";
import type { RefObject } from "preact";

export interface DisclosurePanel {
  open: boolean;
  toggle: () => void;
  panelRef: RefObject<HTMLDivElement>;
  triggerRef: RefObject<HTMLButtonElement>;
}

/**
 * State for a non-modal disclosure panel (the compact shell's account and display settings).
 *
 * The panel closes when `resetKey` changes (for example, on navigation), on a pointer press or
 * focus move outside the panel and its trigger, and on Escape, which also returns focus to the
 * trigger. Events inside `modalRef` are left to that modal dialog: it opens from inside the panel,
 * so the panel stays open behind it and focus can return to the control that opened the dialog.
 */
export function useDisclosurePanel(
  resetKey: string,
  modalRef: RefObject<HTMLDialogElement>,
): DisclosurePanel {
  const [open, setOpen] = useState(false);
  const panelRef = useRef<HTMLDivElement>(null);
  const triggerRef = useRef<HTMLButtonElement>(null);

  useEffect(() => {
    setOpen(false);
  }, [resetKey]);

  // A layout effect, so that Escape already works at the moment the panel appears.
  useLayoutEffect(() => {
    if (!open) return;
    const inside = (target: EventTarget | null) =>
      target instanceof Node && (
        panelRef.current?.contains(target) === true ||
        triggerRef.current?.contains(target) === true ||
        modalRef.current?.contains(target) === true
      );
    const onPointerDown = (event: PointerEvent) => {
      if (!inside(event.target)) setOpen(false);
    };
    const onFocusIn = (event: FocusEvent) => {
      if (!inside(event.target)) setOpen(false);
    };
    const onKeyDown = (event: KeyboardEvent) => {
      if (event.key !== "Escape" || modalRef.current?.open) return;
      setOpen(false);
      triggerRef.current?.focus();
    };
    document.addEventListener("pointerdown", onPointerDown);
    document.addEventListener("focusin", onFocusIn);
    document.addEventListener("keydown", onKeyDown);
    return () => {
      document.removeEventListener("pointerdown", onPointerDown);
      document.removeEventListener("focusin", onFocusIn);
      document.removeEventListener("keydown", onKeyDown);
    };
  }, [open, modalRef]);

  return { open, toggle: () => setOpen((current) => !current), panelRef, triggerRef };
}
