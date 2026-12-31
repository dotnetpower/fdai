// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

  /* ------------------------------------------------------------------
     What the operator sees, as text for the chat. Each screen builds its detail panel from its own
     data, so the chat gets the panel itself instead of one more lookup per screen. The text is read
     when a button in the panel is pressed, because asking closes the panel.
     ------------------------------------------------------------------ */
  window.fdaiScreenText = (function () {
    const ITEM_LIMIT = 6000;
    const SCREEN_LIMIT = 2500;
    const PANELS = "#fdaiDrawerPanel, #fdaiFloatDrawer, [data-float-inspector='panel'], dialog, [role='dialog']";
    const SKIPPED = new Set(["SCRIPT", "STYLE", "TEMPLATE", "SVG", "CANVAS", "NAV", "INPUT", "SELECT", "TEXTAREA", "NOSCRIPT"]);
    // The buttons of the panel frame say nothing about the item. Buttons inside the content may be rows.
    const FRAME = "#fdaiDrawerAskChat, #fdaiDrawerDismiss, #fdaiDrawerClose, .cs-pin-btn";
    const INLINE = new Set(["A", "ABBR", "B", "CODE", "EM", "I", "KBD", "LABEL", "MARK", "S", "SMALL", "SPAN", "STRONG", "SUB", "SUP", "TIME", "BUTTON"]);
    const oneLine = (value) => String(value || "").replace(/\s+/g, " ").trim();
    let pressed = null;
    let pending = null;
    let remembered = null;

    function read(root, limit) {
      const lines = [];
      let line = "";
      let size = 0;
      const end = () => {
        const text = oneLine(line);
        line = "";
        if (!text || text === lines[lines.length - 1]) return;
        lines.push(text);
        size += text.length + 1;
      };
      const walk = (node) => {
        if (size > limit) return;
        if (node.nodeType === 3) { line += node.nodeValue; return; }
        if (node.nodeType !== 1 || SKIPPED.has(node.tagName.toUpperCase()) || node.id === "fdaiChatSidebar" || node.matches(FRAME)) return;
        // The content of a closed <details> still counts: it is one click away and has no display:none.
        if (node.hidden || node.getAttribute("aria-hidden") === "true") return;
        const style = window.getComputedStyle(node);
        if (style.display === "none" || style.visibility === "hidden") return;
        if (node.tagName === "TR") {
          end();
          lines.push([...node.cells].map((cell) => read(cell, limit).text.replace(/\n/g, " ")).join(" | "));
          size += lines[lines.length - 1].length + 1;
          return;
        }
        if (node.tagName === "BR") { end(); return; }
        const inline = INLINE.has(node.tagName) && !/^(block|flex|grid)/.test(style.display);
        if (inline) line += " ";
        else if (node.tagName !== "DD") end();
        node.childNodes.forEach(walk);
        if (node.tagName === "DT") line += ": ";
        else if (inline) line += " ";
        else end();
      };
      root.childNodes.forEach(walk);
      end();
      const text = lines.join("\n");
      return { text: text.slice(0, limit), cut: text.length > limit || size > limit };
    }

    /* The widest that fits first: a button in one section of a panel asks about the whole panel. */
    function itemOf(button) {
      const whole = [PANELS, "aside, .wb-col-inspector", "tr"].map((kind) => button.closest(kind)).find(Boolean);
      if (whole) return whole;
      const kind = "article, .card, .v2-card, section";
      let item = button.closest(kind);
      while (item && oneLine(item.textContent).length < 400 && item.parentElement.closest(kind)) item = item.parentElement.closest(kind);
      return item;
    }

    const isShown = (node) => !node.hidden && !node.closest("[hidden], #fdaiChatSidebar") && node.getClientRects().length > 0;
    const openPanel = () => [...document.querySelectorAll(PANELS)].filter(isShown).pop() || null;

    document.addEventListener("click", (event) => {
      const button = event.target.closest?.("button, a, [role='button']");
      const item = button && !button.closest("#fdaiChatSidebar") && itemOf(button);
      pressed = item ? { ...read(item, ITEM_LIMIT), at: Date.now() } : null;
    }, true);

    /* A question was prepared from an item or, without one, from the whole screen. */
    function keep(wholeScreen) {
      const panel = openPanel();
      const main = document.querySelector("main");
      if (wholeScreen) pending = main ? read(main, ITEM_LIMIT) : null;
      else if (pressed && Date.now() - pressed.at < 3000) pending = { text: pressed.text, cut: pressed.cut };
      else pending = panel ? read(panel, ITEM_LIMIT) : null;
      pressed = null;
    }

    /* For the question that is sent now. The first one is about the item. Later ones may be about anything. */
    function take() {
      if (pending && pending.text) {
        remembered = pending;
        pending = null;
        return { item: true, ...remembered };
      }
      const panel = openPanel();
      const main = document.querySelector("main");
      const parts = [panel ? read(panel, ITEM_LIMIT) : remembered, main ? read(main, SCREEN_LIMIT) : null].filter((part) => part && part.text);
      return parts.length ? { item: false, text: parts.map((part) => part.text).join("\n"), cut: parts.some((part) => part.cut) } : null;
    }

    function forget() {
      pending = null;
      remembered = null;
    }

    return { read, keep, take, forget };
  })();

