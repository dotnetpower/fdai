// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

  // <fdai-canvas>
  // The shared canvas (window.FdaiParts.canvas) for screens whose centre is a diagram: moving, zooming, the change
  // from one picture to the next, pointing at cards, and staying visible beside the detail drawer.
  // The screen draws its cards and lines into `world()` and decides what a click means. Styles: .fp-canvas in
  // fdai-console-parts.css. In use: the system map and the ontology screen.
  //
  //   const cv = FdaiParts.canvas(box, {
  //     item: ".my-card",          what lights up under the mouse; every one carries data-key
  //     frame: ".my-frame",        boxes around cards: they also grow and shrink when they move
  //     lines: ".my-lines",        line layers: they fade instead of moving
  //     onPoint: (card | null),    light the links of this card, or put them out
  //     pointing: () => boolean,   false while pointing must not change the picture (something is chosen)
  //     onEmpty: () => {},         a click on an empty place
  //     onEscape: () => boolean,   true when the key did something
  //   });
  //   cv.size(w, h); cv.fit();                       after drawing
  //   const enter = cv.swap(); draw(); enter();      another picture: `enter({ deeper, at })`
  //   const old = cv.places(); draw(); cv.settle(old);   the same picture, changed
  //
  // Cards, frames and line layers are direct children of the world and stand at left/top. Controls inside the box
  // carry .fp-canvas-float: they are neither dragged nor zoomed. What reacts to a click is a button, a link, or
  // carries data-click. All motion stops for people who ask for reduced motion.
  //
  // The browser reaches every card: find in page, a screen reader and scrollIntoView() scroll the view, and the
  // picture takes that over. The view rests far from its start, because a browser never scrolls before the start.
  (() => {
    const { tx } = window.FdaiParts;
    const DOT = 22, KEEP = 90, HOME = 40000, FLOAT = ".fp-canvas-float", CLICKS = `button, a, [role="button"], [data-click], ${FLOAT}`;
    const reduced = matchMedia("(prefers-reduced-motion: reduce)");
    const ENDS = "onscrollend" in window; // not every browser says when a scroll ends
    const EASE = "cubic-bezier(.3, .3, .2, 1)";
    const play = (node, frames, ms, more) => (reduced.matches || !node ? null : node.animate(frames, { duration: ms, easing: EASE, ...more }));
    const div = (cls, ...kids) => { const n = document.createElement("div"); n.className = cls; n.append(...kids); return n; };
    const drawerIsOver = () => { const b = document.getElementById("fdaiDrawerBackdrop"); return Boolean(b && !b.hidden && !b.classList.contains("is-pin-docked")); };

    // How to change the size, said the same way on every diagram: a small text that always stands beside the
    // buttons, and a short notice for a scroll without the key. Who has done it once sees no notice any more.
    const KEY = /Mac|iPhone|iPad/i.test(navigator.platform || navigator.userAgent || "") ? "⌘" : "Ctrl";
    const zoomText = () => tx(`${KEY} + 스크롤로 확대/축소`, `${KEY} + scroll to zoom`);
    let knows = false, shownAt = -1e9;
    /** The text. `touch` says that two fingers work here too; elsewhere a touch screen shows no text. */
    window.FdaiParts.zoomNote = ({ touch = false } = {}) => {
      const mouse = document.createElement("span"), hand = document.createElement("span"), note = document.createElement("span");
      note.className = "fp-zoom-note"; mouse.className = "is-mouse"; note.append(mouse); if (touch) { hand.className = "is-touch"; note.append(hand); }
      note.fill = () => { mouse.textContent = zoomText(); hand.textContent = tx("두 손가락으로 확대/축소", "Pinch to zoom"); }; note.fill();
      return note;
    };
    addEventListener("fdai:i18n-ready", () => document.querySelectorAll(".fp-zoom-note").forEach((n) => n.fill?.()));
    /** The notice, for a scroll over `host` without the key. */
    window.FdaiParts.zoomFlash = (host) => {
      if (knows || performance.now() - shownAt < 6000) return;
      shownAt = performance.now(); document.querySelectorAll(".fp-zoom-flash").forEach((n) => n.remove());
      const pill = div("fp-zoom-flash", zoomText()); pill.setAttribute("aria-hidden", "true"); host.append(pill);
      // Low in the part of the diagram that is in the window, above the buttons: titles stand at the top.
      const r = host.getBoundingClientRect(); pill.style.top = `${Math.max(14, Math.min(r.bottom, innerHeight - 56) - r.top - 96)}px`;
      setTimeout(() => { pill.classList.add("is-going"); setTimeout(() => pill.remove(), 200); }, 1800);
    };
    /** Call it when the size was changed with the key. */
    window.FdaiParts.zoomKnown = () => { knows = true; document.querySelectorAll(".fp-zoom-flash").forEach((n) => n.remove()); };

    window.FdaiParts.canvas = (box, o = {}) => {
      const dots = div("fp-canvas-dots"), fingers = new Map();
      let world = div("fp-canvas-world"), layer = div("fp-canvas-layer", world);
      const inner = div("fp-canvas-home", layer), view = div("fp-canvas-view", inner);
      inner.style.left = inner.style.top = `${HOME}px`;
      let size = { w: 1, h: 1 };
      // `at` is where the picture stands, `aim` is where it goes. Every step covers a share of what is left,
      // so a new aim on the way neither jumps nor starts again.
      let at = { x: 0, y: 0, z: 1 }, aim = { ...at }, frame = 0, last = 0, pace = 60, rest = 0;
      let moved = 0, gap = 0, tap = null, changed = -1e9, told = -1e9, still = 0;

      function paint() {
        world.style.transform = `translate(${at.x}px,${at.y}px) scale(${at.z})`;
        dots.style.transform = `translate(${((at.x % DOT) + DOT) % DOT}px,${((at.y % DOT) + DOT) % DOT}px)`;
        const w = world; w.classList.add("is-moving"); clearTimeout(rest); rest = setTimeout(() => w.classList.remove("is-moving"), 160); // sharp text again at rest
      }
      function tick(t) {
        frame = 0;
        const k = 1 - Math.exp(-Math.min(40, t - last || 16) / pace); last = t;
        const dx = aim.x - at.x, dy = aim.y - at.y, dz = aim.z - at.z, near = Math.abs(dx) + Math.abs(dy) < 0.6 && Math.abs(dz) < 0.0012;
        if (near) at = { ...aim }; else { at.x += dx * k; at.y += dy * k; at.z += dz * k; }
        paint(); if (!near) frame = requestAnimationFrame(tick);
      }
      let kept = [HOME, HOME]; // the last scroll that counts
      const back = () => { [view.scrollLeft, view.scrollTop] = kept; }, home = () => { kept = [HOME, HOME]; back(); };
      /** Turns what the browser scrolled into a move of the picture. Nothing changes on the screen. */
      function takeOver() {
        clearTimeout(still);
        if (!view.clientWidth) return;
        if (view.scrollLeft < HOME / 2) return home(); // it was hidden and forgot where it was
        const dx = view.scrollLeft - HOME, dy = view.scrollTop - HOME;
        if (!dx && !dy) return;
        home(); at.x -= dx; at.y -= dy; aim = { ...at }; paint();
      }
      const stop = () => { cancelAnimationFrame(frame); frame = 0; };
      /** Moves the picture there: softly, or at once with `ms` 0. */
      function glide(to, ms = 60) {
        takeOver(); Object.assign(aim, to); pace = ms;
        if (!ms || reduced.matches) { stop(); at = { ...aim }; return paint(); }
        if (!frame) { last = performance.now(); frame = requestAnimationFrame(tick); }
      }
      /** Moves by hand. A part of the picture always stays in sight. */
      function pan(dx, dy, ms = 60) {
        takeOver();
        const hold = (v, room, len) => Math.min(room - KEEP, Math.max(KEEP - len * aim.z, v));
        glide({ x: hold(aim.x + dx, box.clientWidth, size.w), y: hold(aim.y + dy, box.clientHeight, size.h) }, ms);
      }
      function zoom(by, x = box.clientWidth / 2, y = box.clientHeight / 2, ms = 60) {
        takeOver();
        const z = Math.max(0.2, Math.min(2, aim.z * by));
        glide({ x: x - (x - aim.x) * (z / aim.z), y: y - (y - aim.y) * (z / aim.z), z }, ms);
      }
      /** `all` shows everything. Otherwise the text stays readable: `floor` is the smallest size, or "width" to fit
          the width. `main` is the place that matters when not all fits, `top` keeps a small picture near the top. */
      function fit({ all = false, floor = "width", max = all ? 1.15 : 1.1, main = null, top = false, ms = 0 } = {}) {
        const pad = innerWidth <= 900 ? 12 : DOT, W = box.clientWidth, H = box.clientHeight, w = (W - 2 * pad) / size.w, h = (H - 2 * pad) / size.h;
        const z = Math.max(Math.min(w, h, max), all ? 0 : floor === "width" ? Math.max(0.55, Math.min(w, 1)) : floor);
        const place = (room, len, mid) => (len * z <= room - 2 * pad + 1 ? (room - len * z) / 2 : main ? Math.min(pad, Math.max(room - pad - len * z, room / 2 - mid * z)) : pad);
        const y = place(H, size.h, main?.y);
        glide({ z, x: place(W, size.w, main?.x), y: top && y > pad ? Math.min(60, y) : y }, ms);
      }
      /** The upper and lower end of the canvas in the window, without the notice strip at the bottom of the page. */
      function span(r) {
        const strip = document.querySelector(".fdai-global-ticker")?.getBoundingClientRect(), page = box.closest("main")?.getBoundingClientRect();
        const top = Math.max(0, (page?.top || 0) - r.top), end = Math.min(r.height, (strip?.height ? Math.min(strip.top, innerHeight) : innerHeight) - r.top);
        return end - top < 200 ? [0, r.height] : [top, end]; // hardly in the window: the page has to scroll first
      }
      /** Brings a card into the part of the canvas that no panel, button or notice covers. */
      function reveal(node, ms = 85) {
        if (!node || !world.contains(node)) return;
        takeOver(); let x = 0, y = 0; for (let n = node; n && n !== world; n = n.offsetParent) { x += n.offsetLeft; y += n.offsetTop; }
        const r = box.getBoundingClientRect(), panel = document.getElementById("fdaiDrawerPanel"), m = 30;
        const room = drawerIsOver() && innerWidth > 900 ? Math.max(320, Math.min(r.width, innerWidth - (panel?.offsetWidth || 0) - r.left)) : r.width;
        const x0 = x * aim.z + aim.x, x1 = x0 + node.offsetWidth * aim.z, y0 = y * aim.z + aim.y, y1 = y0 + node.offsetHeight * aim.z;
        const [top, end] = span(r), dx = x0 < m ? m - x0 : x1 > room - m ? Math.max(room - m - x1, m - x0) : 0;
        let dy = y0 < top + m ? top + m - y0 : y1 > end - m ? Math.max(end - m - y1, top + m - y0) : 0;
        for (const n of (box.parentElement || box).querySelectorAll(FLOAT)) { // some screens put them beside the box
          const f = n.getBoundingClientRect(), up = f.top - r.top - 8 - (y1 + dy);
          if (!f.width || f.right - r.left <= x0 + dx || f.left - r.left >= x1 + dx || f.bottom - r.top <= y0 + dy || up >= 0) continue;
          if (y0 + dy + up >= top) dy += up; // a card too tall to stand above the buttons stays at the top
        }
        if (dx || dy) glide({ x: aim.x + dx, y: aim.y + dy }, ms);
      }

      // ---- From one picture to the next
      const inside = (e) => { const r = box.getBoundingClientRect(); return { x: e.clientX - r.left, y: e.clientY - r.top }; };
      const middle = (node) => { const b = box.getBoundingClientRect(), r = node.getBoundingClientRect(); return { x: r.left + r.width / 2 - b.left, y: r.top + r.height / 2 - b.top }; };
      /** Puts an empty world over the present picture. The returned step, called after drawing and fitting, moves
          from the old one into the new one. It starts at `at` (a card or a point), or where the person clicked. */
      function swap(from) {
        changed = performance.now(); box.querySelectorAll(".fp-canvas-layer.is-old").forEach((n) => n.remove());
        if (!world.childElementCount) return () => {};
        const old = layer, start = from instanceof Element ? middle(from) : from || null;
        stop(); world = div("fp-canvas-world"); layer = div("fp-canvas-layer", world);
        old.classList.add("is-old"); old.inert = true; old.after(layer);
        const next = layer;
        return ({ deeper = true, at: to } = {}) => {
          const p = to instanceof Element ? middle(to) : to || start || (tap && changed - tap.t < 1500 ? tap : { x: box.clientWidth / 2, y: box.clientHeight / 2 });
          for (const n of [old, next]) n.style.transformOrigin = `${p.x}px ${p.y}px`;
          const out = play(old, [{ opacity: 1, scale: 1 }, { opacity: 0, scale: deeper ? 1.1 : 0.95 }], 190, { fill: "forwards" });
          if (!out) return old.remove();
          old.classList.add("is-going"); next.classList.add("is-going"); out.onfinish = () => old.remove();
          play(next, [{ opacity: 0, scale: deeper ? 0.94 : 1.04 }, { opacity: 1, scale: 1 }], 320).onfinish = () => next.classList.remove("is-going");
        };
      }
      const lineLayers = () => (o.lines ? [...world.children].filter((n) => n.matches(o.lines) && !n.classList.contains("is-gone")) : []);
      const keyed = () => [...world.children].filter((n) => n.dataset?.key && !n.classList.contains("is-gone"));
      /** Where everything with a key stands right now, also in the middle of a move. */
      function places() {
        const w = world.getBoundingClientRect(), all = new Map();
        for (const n of keyed()) { const r = n.getBoundingClientRect(); all.set(n.dataset.key, { n, x: (r.left - w.left) / at.z, y: (r.top - w.top) / at.z, w: r.width / at.z, h: r.height / at.z }); }
        return { all, lines: lineLayers() };
      }
      /** What stays slides to its new place, what is new appears, what is gone fades. */
      function settle(before, by = { x: 0, y: 0 }) {
        changed = performance.now(); if (reduced.matches) return;
        const now = new Set(), jobs = [];
        for (const n of keyed()) {
          const old = before.all.get(n.dataset.key), x = n.offsetLeft, y = n.offsetTop, w = n.offsetWidth, h = n.offsetHeight;
          now.add(n.dataset.key);
          if (!old) { jobs.push([n, [{ opacity: 0, scale: 0.96 }, { opacity: 1, scale: 1 }], 260]); continue; }
          const dx = old.x - by.x - x, dy = old.y - by.y - y, grown = o.frame && n.matches(o.frame) && (Math.abs(old.w - w) > 1 || Math.abs(old.h - h) > 1);
          if (Math.abs(dx) + Math.abs(dy) < 2.5 && !grown) continue;
          jobs.push([n, [{ translate: `${dx}px ${dy}px`, ...(grown ? { width: `${old.w}px`, height: `${old.h}px` } : {}) }, { translate: "0 0", ...(grown ? { width: `${w}px`, height: `${h}px` } : {}) }], 280]);
        }
        const gone = [...before.all].filter(([k]) => !now.has(k)).map(([, x]) => x.n);
        if (!jobs.length && !gone.length) return;
        const lines = lineLayers();
        jobs.forEach((j) => play(...j));
        for (const n of [...before.lines, ...gone]) {
          if (n.isConnected) continue;
          delete n.dataset.key; n.classList.add("is-gone"); n.inert = true; n.style.translate = `${-by.x}px ${-by.y}px`; world.prepend(n);
          play(n, [{ opacity: 1 }, { opacity: 0 }], 160, { fill: "forwards" }).onfinish = () => n.remove();
        }
        lines.forEach((n) => play(n, [{ opacity: 0 }, { opacity: 0, offset: 0.4 }, { opacity: 1 }], 380));
      }

      // ---- Mouse, fingers and keys
      box.addEventListener("wheel", (e) => {
        if (e.target.closest(FLOAT)) return;
        e.preventDefault();
        const u = e.deltaMode ? 33 : 1, dx = e.deltaX * u, dy = e.deltaY * u, p = inside(e);
        // A touchpad sends many small steps that are smooth already. A mouse wheel sends few large ones.
        const ms = Math.max(Math.abs(dx), Math.abs(dy)) < 40 ? 18 : 55;
        if (e.ctrlKey || e.metaKey) { window.FdaiParts.zoomKnown(); return zoom(Math.exp(-dy * 0.0022), p.x, p.y, ms); }
        window.FdaiParts.zoomFlash(box);
        if (e.shiftKey && !dx) pan(-dy, 0, ms); else pan(-dx, -dy, ms);
      }, { passive: false });
      box.addEventListener("pointerdown", (e) => {
        if (e.button || e.target.closest(FLOAT)) return;
        fingers.set(e.pointerId, [e.clientX, e.clientY]); moved = 0; gap = 0; tap = { ...inside(e), t: performance.now(), dx: 0, dy: 0 };
        // First what the browser has just scrolled, then the stop. The other way round the picture jumps back by
        // that scroll between press and release, and the click misses its card.
        takeOver(); if (frame) glide({ ...at }, 0);
      });
      addEventListener("pointermove", (e) => {
        const was = fingers.get(e.pointerId); if (!was) return;
        const dx = e.clientX - was[0], dy = e.clientY - was[1]; fingers.set(e.pointerId, [e.clientX, e.clientY]);
        if (fingers.size === 1) {
          const small = moved <= 5; moved += Math.abs(dx) + Math.abs(dy); tap.dx += dx; tap.dy += dy;
          if (moved > 5) { box.classList.add("is-dragged"); if (small) pan(tap.dx, tap.dy, 0); else pan(dx, dy, 0); }
        } else if (fingers.size === 2) {
          const [a, b] = [...fingers.values()], d = Math.hypot(a[0] - b[0], a[1] - b[1]), r = box.getBoundingClientRect();
          if (gap) zoom(d / gap, (a[0] + b[0]) / 2 - r.left, (a[1] + b[1]) / 2 - r.top, 0);
          gap = d; moved = 99;
        }
      });
      const drop = (e) => { fingers.delete(e.pointerId); gap = 0; if (!fingers.size) box.classList.remove("is-dragged"); };
      addEventListener("pointerup", drop); addEventListener("pointercancel", drop);
      box.addEventListener("click", (e) => {
        // The end of a drag is no click, nor is the second half of a double click that has already changed the picture.
        if (moved > 5 || (e.detail > 1 && performance.now() - changed < 450)) { e.stopPropagation(); e.preventDefault(); moved = 0; return; }
        if (!e.target.closest(CLICKS)) o.onEmpty?.();
      }, true);
      box.addEventListener("dblclick", (e) => { if (e.target.closest(CLICKS)) return; const p = inside(e); zoom(e.shiftKey ? 1 / 1.5 : 1.5, p.x, p.y, 80); });
      box.addEventListener("keydown", (e) => {
        if (e.ctrlKey || e.metaKey || e.altKey || e.target.closest(`input, select, textarea, ${FLOAT}`)) return;
        const by = { ArrowLeft: [90, 0], ArrowRight: [-90, 0], ArrowUp: [0, 90], ArrowDown: [0, -90] }[e.key];
        if (by) pan(...by);
        else if (e.key === "+" || e.key === "=") zoom(1.2);
        else if (e.key === "-") zoom(1 / 1.2);
        else if (e.key === "0") fit({ all: true, ms: 80 });
        else if (e.key !== "Escape" || !o.onEscape?.()) return;
        e.preventDefault();
      });
      box.addEventListener("scroll", () => { box.scrollTop = 0; box.scrollLeft = 0; });
      view.addEventListener("scroll", () => {
        // A key has moved the focus: the picture glides there by itself. A drag scrolls nothing.
        if (fingers.size || performance.now() - told < 250) return back();
        kept = [view.scrollLeft, view.scrollTop];
        // Only the browser scrolls away from the start. A picture that still glides would move its target away.
        if (frame && (kept[0] !== HOME || kept[1] !== HOME)) { stop(); aim = { ...at }; }
        // A smooth scroll comes in many steps, and on a slow computer far apart. Taking over between two would end it.
        if (!ENDS) { clearTimeout(still); still = setTimeout(takeOver, 120); }
      });
      if (ENDS) view.addEventListener("scrollend", takeOver);
      new ResizeObserver(() => { if (view.clientWidth && view.scrollLeft < HOME / 2) home(); }).observe(view);
      box.addEventListener("focusin", (e) => {
        if (e.target === box || !e.target.matches(":focus-visible") || e.target.closest(FLOAT)) return;
        back(); reveal(e.target); told = performance.now();
      });

      // Pointing lights a card after a short stay and puts it out a little later, so passing over cards stays calm.
      // A new picture under a resting mouse lights nothing: only a real movement counts.
      let over = null, wait = 0;
      const free = () => !o.pointing || o.pointing();
      const point = (node, ms) => { clearTimeout(wait); wait = setTimeout(() => { if (free() && (!node || node.isConnected)) o.onPoint?.(node); }, ms); };
      if (o.item && o.onPoint) {
        box.addEventListener("pointermove", (e) => {
          if (e.pointerType === "touch" || fingers.size || !free() || !(e.movementX || e.movementY)) return;
          const node = e.target.closest(o.item); if (node === over) return;
          over = node; point(node, node ? 60 : 240);
        });
        box.addEventListener("pointerleave", () => { if (over) point(null, 160); over = null; });
      }

      box.classList.add("fp-canvas"); box.replaceChildren(dots, view, ...box.querySelectorAll(`:scope > ${FLOAT}`));
      home(); box.tabIndex = 0; box.setAttribute("role", "group");

      /** The buttons for the size, in the reader's language. Put them into the box or beside it. */
      function buttons() {
        const all = [["−", tx("축소", "Zoom out"), () => zoom(1 / 1.2)], [tx("전체 보기", "Show all"), tx("전체가 보이게 맞추기", "Fit everything"), () => fit({ all: true, ms: 85 })], ["+", tx("확대", "Zoom in"), () => zoom(1.2)]];
        return div(`fp-canvas-zoom ${FLOAT.slice(1)}`, window.FdaiParts.zoomNote({ touch: true }), ...all.map(([text, label, run]) => {
          const b = document.createElement("button"); b.type = "button"; b.textContent = text; b.title = label; b.setAttribute("aria-label", label); b.addEventListener("click", run); return b;
        }));
      }
      return {
        world: () => world, size: (w, h) => { size = { w, h }; world.style.width = `${w}px`; world.style.height = `${h}px`; },
        glide, pan, zoom, fit, reveal, swap, places, settle, play, buttons, reduced: () => reduced.matches, dragged: () => fingers.size > 0 && moved > 5,
        /** Moves the picture and its aim together, for a card that has to stay under the mouse. */
        shift: (dx, dy) => { const x = dx * at.z, y = dy * at.z; at.x += x; at.y += y; aim.x += x; aim.y += y; paint(); },
      };
    };
  })();
  // </fdai-canvas>
