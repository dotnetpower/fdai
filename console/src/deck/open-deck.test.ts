// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

import { afterEach, describe, expect, it, vi } from "vitest";
import {
  DECK_OPEN_EVENT,
  DECK_OPEN_READY_EVENT,
  DECK_STATE_EVENT,
  DECK_TOGGLE_EVENT,
  hasPendingDeckOpen,
  isDeckOpen,
  isGeneralDeckOpen,
  isDeckOpenListenerReady,
  DECK_WORKSPACE_NAVIGATION_EVENT,
  installWorkspaceDeckNavigationHandler,
  clearPendingDeckOpenRequests,
  acknowledgeDeckOpenEvent,
  openDeckWithContext,
  openDeckWithPrompt,
  publishDeckOpenState,
  requestDeckToggle,
  requestWorkspaceDeckCloseForNavigation,
  setDeckOpenListenerReady,
} from "./open-deck";

class FakeCustomEvent<T> {
  readonly type: string;
  readonly detail: T;
  constructor(type: string, init?: { detail?: T }) {
    this.type = type;
    this.detail = (init?.detail ?? {}) as T;
  }
}

afterEach(() => {
  setDeckOpenListenerReady(false);
  clearPendingDeckOpenRequests();
  publishDeckOpenState(false);
  vi.unstubAllGlobals();
});

describe("openDeckWithPrompt", () => {
  it("dispatches the deck-open event with a seeded prompt", () => {
    const dispatched: FakeCustomEvent<{ prompt?: string }>[] = [];
    setDeckOpenListenerReady(true);
    vi.stubGlobal("CustomEvent", FakeCustomEvent);
    vi.stubGlobal("window", {
      dispatchEvent: (e: FakeCustomEvent<{ prompt?: string }>) => dispatched.push(e),
    });

    openDeckWithPrompt("what is the root cause?");

    expect(dispatched).toHaveLength(1);
    expect(dispatched[0]?.type).toBe(DECK_OPEN_EVENT);
    expect(dispatched[0]?.detail.prompt).toBe("what is the root cause?");
  });

  it("dispatches an event with no prompt when none is given", () => {
    const dispatched: FakeCustomEvent<{ prompt?: string }>[] = [];
    setDeckOpenListenerReady(true);
    vi.stubGlobal("CustomEvent", FakeCustomEvent);
    vi.stubGlobal("window", {
      dispatchEvent: (e: FakeCustomEvent<{ prompt?: string }>) => dispatched.push(e),
    });

    openDeckWithPrompt();

    expect(dispatched).toHaveLength(1);
    expect(dispatched[0]?.detail.prompt).toBeUndefined();
  });

  it("is a no-op when window is unavailable (SSR)", () => {
    vi.stubGlobal("window", undefined);
    expect(() => openDeckWithPrompt("x")).not.toThrow();
  });
});

describe("openDeckWithContext", () => {
  it("defers until the lazy Command Deck listener is ready", () => {
    const dispatch = vi.fn();
    vi.stubGlobal("CustomEvent", FakeCustomEvent);
    vi.stubGlobal("window", { dispatchEvent: dispatch });

    expect(isDeckOpenListenerReady()).toBe(false);
    expect(openDeckWithContext({ onlyWhenIdle: true })).toBe(true);
    expect(hasPendingDeckOpen()).toBe(true);
    expect(dispatch).toHaveBeenCalledTimes(2);
    expect((dispatch.mock.calls[0]?.[0] as Event).type).toBe("fdai:deck:activate");

    setDeckOpenListenerReady(true);
    expect(hasPendingDeckOpen()).toBe(false);
    expect(dispatch).toHaveBeenCalledTimes(4);
    expect((dispatch.mock.calls[2]?.[0] as FakeCustomEvent<Record<string, unknown>>).type)
      .toBe(DECK_OPEN_EVENT);
    expect((dispatch.mock.calls[3]?.[0] as Event).type).toBe(DECK_OPEN_READY_EVENT);
  });

  it("reports when an idle-only open request is deferred", () => {
    vi.stubGlobal("CustomEvent", FakeCustomEvent);
    vi.stubGlobal("window", { dispatchEvent: () => false });
    setDeckOpenListenerReady(true);

    expect(openDeckWithContext({ onlyWhenIdle: true })).toBe(false);
  });

  it("dispatches immediately when a mounted listener acknowledges stale readiness", () => {
    const dispatched: Event[] = [];
    vi.stubGlobal("CustomEvent", FakeCustomEvent);
    vi.stubGlobal("window", {
      dispatchEvent: (event: Event) => {
        dispatched.push(event);
        acknowledgeDeckOpenEvent(event);
        return true;
      },
    });

    expect(openDeckWithContext({ prompt: "investigate", submitPrompt: true })).toBe(true);
    expect(dispatched).toHaveLength(2);
    expect(dispatched[0]?.type).toBe("fdai:deck:activate");

    setDeckOpenListenerReady(true);
    expect(dispatched).toHaveLength(3);
    expect(dispatched[2]?.type).toBe(DECK_OPEN_READY_EVENT);
  });

  it("dispatches a fresh agent-conversation request", () => {
    const dispatched: FakeCustomEvent<Record<string, unknown>>[] = [];
    setDeckOpenListenerReady(true);
    vi.stubGlobal("CustomEvent", FakeCustomEvent);
    vi.stubGlobal("window", {
      dispatchEvent: (event: FakeCustomEvent<Record<string, unknown>>) =>
        dispatched.push(event),
    });

    openDeckWithContext({
      sessionLabel: "Heimdall",
      newConversation: true,
      targetAgent: "Heimdall",
      prompt: "What has Heimdall been working on?",
    });

    expect(dispatched[0]?.detail).toMatchObject({
      sessionLabel: "Heimdall",
      newConversation: true,
      targetAgent: "Heimdall",
    });
    expect(dispatched[0]?.detail.sessionKey).toBeUndefined();
  });

  it("dispatches a structured incident binding", () => {
    const dispatched: FakeCustomEvent<Record<string, unknown>>[] = [];
    setDeckOpenListenerReady(true);
    vi.stubGlobal("CustomEvent", FakeCustomEvent);
    vi.stubGlobal("window", {
      dispatchEvent: (event: FakeCustomEvent<Record<string, unknown>>) =>
        dispatched.push(event),
    });

    openDeckWithContext({
      sessionKey: "agent:Var:incident:corr-selected",
      sessionLabel: "Var / INC-selected",
      prompt: "What is the root cause status?",
      binding: {
        kind: "incident",
        incidentId: "INC-selected",
        correlationId: "corr-selected",
        selectedAgent: "Var",
      },
    });

    expect(dispatched).toHaveLength(1);
    expect(dispatched[0]?.detail.binding).toEqual({
      kind: "incident",
      incidentId: "INC-selected",
      correlationId: "corr-selected",
      selectedAgent: "Var",
    });
  });
});

describe("Activity Bar Deck controls", () => {
  it("defers one toggle until the lazy Deck listener is ready", () => {
    const target = new EventTarget();
    const activate = vi.fn();
    const toggle = vi.fn();
    const ready = vi.fn();
    target.addEventListener("fdai:deck:activate", activate);
    target.addEventListener(DECK_TOGGLE_EVENT, toggle);
    target.addEventListener(DECK_OPEN_READY_EVENT, ready);
    vi.stubGlobal("window", target);

    requestDeckToggle();
    expect(activate).toHaveBeenCalledOnce();
    expect(toggle).not.toHaveBeenCalled();

    setDeckOpenListenerReady(true);
    expect(toggle).toHaveBeenCalledOnce();
    expect(ready).toHaveBeenCalledOnce();
  });

  it("cancels two deferred toggles before the Deck mounts", () => {
    const target = new EventTarget();
    const toggle = vi.fn();
    target.addEventListener(DECK_TOGGLE_EVENT, toggle);
    vi.stubGlobal("window", target);

    requestDeckToggle();
    requestDeckToggle();
    setDeckOpenListenerReady(true);

    expect(toggle).not.toHaveBeenCalled();
  });

  it("publishes the current open state and context mode", () => {
    const dispatched: FakeCustomEvent<{ open: boolean; contextMode: string }>[] = [];
    vi.stubGlobal("CustomEvent", FakeCustomEvent);
    vi.stubGlobal("window", {
      dispatchEvent: (event: FakeCustomEvent<{ open: boolean; contextMode: string }>) =>
        dispatched.push(event),
    });

    publishDeckOpenState(true, "general");

    expect(isDeckOpen()).toBe(true);
    expect(isGeneralDeckOpen()).toBe(true);
    expect(dispatched).toHaveLength(1);
    expect(dispatched[0]?.type).toBe(DECK_STATE_EVENT);
    expect(dispatched[0]?.detail).toEqual({ open: true, contextMode: "general" });
  });
});

describe("requestWorkspaceDeckCloseForNavigation", () => {
  it("closes once and returns true when the workspace Deck accepts", () => {
    const target = new EventTarget();
    const closeDeck = vi.fn();
    vi.stubGlobal("window", target);
    const uninstall = installWorkspaceDeckNavigationHandler(() => true, closeDeck);

    expect(requestWorkspaceDeckCloseForNavigation()).toBe(true);
    expect(closeDeck).toHaveBeenCalledOnce();

    uninstall();
    expect(requestWorkspaceDeckCloseForNavigation()).toBe(false);
    expect(closeDeck).toHaveBeenCalledOnce();
  });

  it("returns false when the Deck is closed or not in workspace mode", () => {
    const target = new EventTarget();
    const closeDeck = vi.fn();
    vi.stubGlobal("window", target);
    installWorkspaceDeckNavigationHandler(() => false, closeDeck);

    expect(requestWorkspaceDeckCloseForNavigation()).toBe(false);
    expect(closeDeck).not.toHaveBeenCalled();
  });
});
