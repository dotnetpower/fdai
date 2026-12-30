// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

// Browser side of the lite drawer check: finds what looks clickable, clicks it and reads the panel.

// Runs in the page. Marks the rows to click and returns them, grouped by kind.
function findItems(perKind) {
  const visible = (e) => e.getClientRects().length > 0 && e.checkVisibility({ visibilityProperty: true, opacityProperty: true });
  const root = document.querySelector("main") || document.body;
  const OUTSIDE = "nav,header,[role=dialog],aside,form,[class*=drawer],[class*=inspector],[class*=toolbar],[class*=pagin],[role=tablist],[role=radiogroup],[class*=segmented],[class*=filter]";
  const kinds = new Map();
  const taken = [];
  document.querySelectorAll("[data-drawer-check]").forEach((e) => e.removeAttribute("data-drawer-check"));
  for (const e of root.querySelectorAll("tr,li,article,[data-item],[data-item-id],[data-id],[role=button],[role=row],[role=option],[tabindex='0'],button,a")) {
    if (!visible(e) || e.closest(OUTSIDE) || e.tagName === "TH" || e.disabled || e.getAttribute("aria-disabled") === "true") continue;
    const cls = String(e.className.baseVal ?? e.className);
    if (e.tagName === "A" && !/[?&]item=/.test(e.getAttribute("href") || "")) continue;
    if (e.tagName === "BUTTON" && !(e.dataset.open || e.dataset.item || e.dataset.itemId || e.dataset.id || e.dataset.drawerTitle || /row|card|item|kpi|tile|chip|node|slot|-line\b/i.test(cls))) continue;
    // A row that opens a panel also says whether it is open; a fold or a menu has no data-open.
    if ((e.hasAttribute("aria-expanded") && !e.dataset.open) || /copy|filter/i.test(cls) || /^(복사|copy)$/i.test(e.innerText?.trim().split("\n").pop() || "") && e.tagName === "BUTTON") continue;
    if (!["A", "BUTTON"].includes(e.tagName) && getComputedStyle(e).cursor !== "pointer") continue;
    if (taken.some((o) => o.contains(e))) continue;
    taken.push(e);
    const kind = [e.tagName.toLowerCase(), ...cls.split(/\s+/).filter((c) => c && !/^(is-|has-|active|selected|crit|high|med|low|ok|warn|danger|tone|sev)/i.test(c)).slice(0, 2)].join(".");
    kinds.set(kind, [...(kinds.get(kind) || []), e]);
  }
  // A group with an "all" chooses what the list shows. It opens no panel.
  for (const [kind, list] of kinds) if (list.some((e) => /^(전체|모두|all)\s*\(?[\d,]*\)?\s*[건개]?$/i.test(e.innerText?.trim() || "")) || /^.{0,40}(만 보기|만|only)( \(\d+\))?$/i.test(list[0].innerText?.trim() || "")) kinds.delete(kind);
  // The browser gives no innerText for a row that it has not drawn yet, so its texts are joined line by line.
  const drawn = (e) => [...e.querySelectorAll("*")].flatMap((n) => [...n.childNodes].filter((c) => c.nodeType === 3 && c.data.trim()).map((c) => c.data.trim())).join("\n");
  const text = (e) => (e.innerText || drawn(e) || e.textContent || e.getAttribute("aria-label") || "").trim();
  window.__drawerCheckText = text;
  // How much of its height an item keeps inside the boxes around it that cut their content off.
  const shown = (e) => {
    const height = e.getBoundingClientRect().height;
    let least = 1;
    for (let p = e.parentElement; p && p !== root && height; p = p.parentElement) {
      if (getComputedStyle(p).overflowY !== "visible") least = Math.min(least, p.clientHeight / height);
    }
    return least;
  };
  const items = [];
  for (const [kind, list] of kinds) {
    const picks = [...new Set(Array.from({ length: Math.min(perKind, list.length) }, (_, i, all = Math.min(perKind, list.length)) => (all < 2 ? 0 : Math.round((i * (list.length - 1)) / (all - 1)))))];
    for (const index of picks) items.push({ kind, index, of: list.length, row: text(list[index]), shown: shown(list[index]) });
  }
  window.__drawerCheckKinds = kinds;
  return { items, siblings: Object.fromEntries([...kinds].map(([kind, list]) => [kind, list.slice(0, 300).map(text)])) };
}

// Runs in the page after findItems. Marks one item and says whether it already is the open one.
function markItem({ kind, index }) {
  const e = window.__drawerCheckKinds.get(kind)?.[index];
  if (!e || !e.isConnected) return null;
  document.querySelectorAll("[data-drawer-check]").forEach((o) => o.removeAttribute("data-drawer-check"));
  e.setAttribute("data-drawer-check", "1");
  const flags = [e, ...e.querySelectorAll("[aria-selected=true],[aria-current],[aria-pressed=true]")];
  const open = flags.some((n) => n.getAttribute("aria-selected") === "true" || n.getAttribute("aria-current") || n.getAttribute("aria-pressed") === "true") || /(^|\s)(is-)?(active|selected)(\s|$)/.test(String(e.className.baseVal ?? e.className));
  return { open, row: window.__drawerCheckText(e) };
}

// Runs in the page. All open panels, outermost only. A panel inside the page grows to the largest
// part of the page that does not hold the clicked row, so a list-and-detail screen reads as one panel.
function readPanels(clicked) {
  const visible = (e) => e.getClientRects().length > 0 && e.checkVisibility({ visibilityProperty: true, opacityProperty: true });
  const lines = (text) => text.split("\n").map((s) => s.trim()).filter(Boolean);
  const all = [...document.querySelectorAll("[role=dialog],dialog[open],aside,[class*=drawer],[class*=inspector],[class*=detail],[id*=nspector],[id*=rawer],[id*=etail]")]
    .filter((e) => visible(e) && !e.closest("nav") && !/sidebar|side-nav/i.test(`${e.className} ${e.id}`) && !e.matches("details,html,body,main"));
  let row = document.querySelector("[data-drawer-check]");
  if (!row && clicked) {
    const [tag, ...classes] = clicked.kind.split(".");
    row = document.querySelectorAll([tag, ...classes.map((c) => CSS.escape(c))].join("."))[clicked.index] || null;
  }
  const main = document.querySelector("main") || document.body;
  const grow = (e) => {
    while (row && e.parentElement && e.parentElement !== main && main.contains(e.parentElement) && !e.contains(row) && !e.parentElement.contains(row)) e = e.parentElement;
    return e;
  };
  const isOverlay = (e) => e.matches("[role=dialog],dialog") || getComputedStyle(e).position === "fixed" || !!e.querySelector("[role=dialog]");
  const roots = [...new Set(all.filter((e) => !all.some((o) => o !== e && o.contains(e) && !o.contains(row))).filter((e) => !row || !e.contains(row)).map((e) => (isOverlay(e) ? e : grow(e))))];
  return roots.map((root) => {
    const readable = [];
    const written = [];
    const walk = document.createTreeWalker(root, NodeFilter.SHOW_TEXT);
    while (walk.nextNode()) {
      const p = walk.currentNode.parentElement;
      if (p && walk.currentNode.data.trim() && visible(p) && !p.closest("details,code,pre,script,style,button")) {
        readable.push(walk.currentNode.data.trim());
        // A question or an answer of a conversation, in pieces because of its bold words and code.
        if (p.closest(".rc-question, .rc-answer")) written.push(walk.currentNode.data.trim());
      }
    }
    // "Label value" pairs: two short texts next to each other in one box.
    const facts = [];
    for (const box of root.querySelectorAll("*")) {
      if (box.childElementCount !== 2 || !visible(box) || box.closest("details,button")) continue;
      const [label, value] = [...box.children].map((c) => (c.innerText || "").trim().replace(/\s+/g, " "));
      if (label && value && label.length <= 24 && value.length <= 80) facts.push([label, value]);
    }
    for (const term of root.querySelectorAll("dt")) {
      const value = term.nextElementSibling;
      if (value?.tagName === "DD" && visible(value)) facts.push([term.innerText.trim(), value.innerText.trim().replace(/\s+/g, " ")]);
    }
    return { key: root.id || String(root.className).slice(0, 60), overlay: isOverlay(root), text: lines(root.innerText).join("\n"), readable: readable.join("\n"), written, facts };
  });
}

module.exports = { findItems, markItem, readPanels };
