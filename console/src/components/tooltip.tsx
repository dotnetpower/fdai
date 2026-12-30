// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

import type { Placement } from "@floating-ui/dom";
import { cloneElement, type ComponentChildren, type JSX, type VNode } from "preact";
import { createPortal } from "preact/compat";
import { useEffect, useId, useLayoutEffect, useRef, useState } from "preact/hooks";

export const TOOLTIP_DELAY_MS = 100;
export const TOOLTIP_EXIT_MS = 50;

type TooltipState = "delayed-open" | "instant-open" | "closed";

interface TooltipTriggerProps {
  readonly "aria-describedby"?: string;
  readonly tabIndex?: number;
  readonly onFocus?: (event: JSX.TargetedFocusEvent<HTMLElement>) => void;
  readonly onBlur?: (event: JSX.TargetedFocusEvent<HTMLElement>) => void;
  readonly onKeyDown?: (event: JSX.TargetedKeyboardEvent<HTMLElement>) => void;
}

interface TooltipProps {
  readonly children: VNode<TooltipTriggerProps>;
  readonly content?: ComponentChildren;
  readonly placement?: Placement;
  readonly delay?: number;
  readonly sideOffset?: number;
  readonly variant?: "backend" | "image-preview";
  readonly anchorClassName?: string;
  readonly anchorStyle?: JSX.CSSProperties;
}

export function Tooltip(props: TooltipProps) {
  if (props.content === undefined || props.content === null || props.content === "") {
    return props.children;
  }
  return <ActiveTooltip {...props} content={props.content} />;
}

function ActiveTooltip({
  children,
  content,
  placement = "top",
  delay,
  sideOffset = 4,
  variant,
  anchorClassName,
  anchorStyle,
}: TooltipProps & { readonly content: ComponentChildren }) {
  const id = useId();
  const anchorRef = useRef<HTMLSpanElement | null>(null);
  const tooltipRef = useRef<HTMLSpanElement | null>(null);
  const openTimerRef = useRef<ReturnType<typeof setTimeout> | null>(null);
  const closeTimerRef = useRef<ReturnType<typeof setTimeout> | null>(null);
  const [state, setState] = useState<TooltipState | null>(null);
  const [position, setPosition] = useState({ x: 0, y: 0, placement });
  const [positioned, setPositioned] = useState(false);
  const pointerDelay = delay ?? (variant === "image-preview" ? 0 : TOOLTIP_DELAY_MS);

  function clearTimer(timerRef: typeof openTimerRef): void {
    if (timerRef.current === null) return;
    clearTimeout(timerRef.current);
    timerRef.current = null;
  }

  function show(openDelay: number): void {
    clearTimer(openTimerRef);
    clearTimer(closeTimerRef);
    if (openDelay === 0) {
      setState("instant-open");
      return;
    }
    openTimerRef.current = setTimeout(() => {
      openTimerRef.current = null;
      setState("delayed-open");
    }, openDelay);
  }

  function hide(): void {
    clearTimer(openTimerRef);
    clearTimer(closeTimerRef);
    setState((current) => {
      if (current === null) return null;
      closeTimerRef.current = setTimeout(() => {
        closeTimerRef.current = null;
        setState(null);
        setPositioned(false);
      }, TOOLTIP_EXIT_MS);
      return "closed";
    });
  }

  useEffect(() => () => {
    clearTimer(openTimerRef);
    clearTimer(closeTimerRef);
  }, []);

  useEffect(() => {
    if (state === null || typeof document === "undefined") return;
    const dismissOnEscape = (event: KeyboardEvent) => {
      if (event.key === "Escape") hide();
    };
    const dismissOutside = (event: PointerEvent) => {
      if (!anchorRef.current?.contains(event.target as Node | null)) hide();
    };
    document.addEventListener("keydown", dismissOnEscape);
    document.addEventListener("pointerdown", dismissOutside);
    return () => {
      document.removeEventListener("keydown", dismissOnEscape);
      document.removeEventListener("pointerdown", dismissOutside);
    };
  }, [state]);

  useLayoutEffect(() => {
    const anchor = anchorRef.current;
    const tooltip = tooltipRef.current;
    if (state === null || anchor === null || tooltip === null) return;

    let active = true;
    let stopAutoUpdate: (() => void) | undefined;
    void import("@floating-ui/dom").then(({ autoUpdate, computePosition, flip, offset, shift }) => {
      if (!active) return;
      const update = () => {
        void computePosition(anchor, tooltip, {
          placement,
          strategy: "fixed",
          middleware: [
            offset(sideOffset),
            flip({ padding: 16 }),
            shift({ padding: 16 }),
          ],
        }).then((next) => {
          if (!active) return;
          setPosition({ x: next.x, y: next.y, placement: next.placement });
          setPositioned(true);
        });
      };
      stopAutoUpdate = autoUpdate(anchor, tooltip, update);
    });
    return () => {
      active = false;
      stopAutoUpdate?.();
    };
  }, [placement, sideOffset, state]);

  const nativeTrigger = typeof children.type === "string" ? children.type : null;
  const naturallyFocusable = nativeTrigger !== null && [
    "a", "button", "input", "select", "textarea",
  ].includes(nativeTrigger);
  const describedTrigger = cloneElement(children, {
    "aria-describedby": state === null ? undefined : id,
    tabIndex: children.props.tabIndex ?? (nativeTrigger !== null && !naturallyFocusable ? 0 : undefined),
    onFocus: (event: JSX.TargetedFocusEvent<HTMLElement>) => {
      children.props.onFocus?.(event);
      show(0);
    },
    onBlur: (event: JSX.TargetedFocusEvent<HTMLElement>) => {
      children.props.onBlur?.(event);
      if (!anchorRef.current?.contains(event.relatedTarget as Node | null)) hide();
    },
    onKeyDown: (event: JSX.TargetedKeyboardEvent<HTMLElement>) => {
      children.props.onKeyDown?.(event);
      if (event.key === "Escape") hide();
    },
  });
  const side = position.placement.split("-")[0];

  return (
    <span
      ref={anchorRef}
      class={`tooltip-anchor${anchorClassName ? ` ${anchorClassName}` : ""}`}
      style={anchorStyle}
      onPointerEnter={(event) => {
        if (event.pointerType !== "touch") show(pointerDelay);
      }}
      onPointerDown={(event) => {
        if (event.pointerType === "touch") show(0);
      }}
      onPointerLeave={hide}
    >
      {describedTrigger}
      {state !== null && typeof document !== "undefined"
        ? createPortal(
            <span
              ref={tooltipRef}
              id={id}
              role="tooltip"
              class="app-tooltip"
              data-state={state}
              data-side={side}
              data-variant={variant}
              style={{
                left: `${position.x}px`,
                top: `${position.y}px`,
                visibility: positioned ? "visible" : "hidden",
              }}
            >
              {content}
            </span>,
            document.fullscreenElement ?? document.body,
          )
        : null}
    </span>
  );
}
