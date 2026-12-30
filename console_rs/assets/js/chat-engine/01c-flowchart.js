// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

  /* 3c. Drawings of an answer (part of the chat-engine IIFE).
     A model writes a drawing as a flowchart in text (```mermaid). This part draws the flowcharts that
     answers use: boxes, arrows with labels and groups. When it cannot read a line, it draws nothing, so
     that the text is shown and no line gets lost. All text goes in as text, never as markup. */

  // <flowchart>
  const FLOW_LINK = /^\s*(<?(?:--+>?|==+>?|-\.+->?|--+[xo]|~~~))\s*(?:\|([^|]*)\|)?\s*/;
  const FLOW_TEXT_LINK = /^\s*(<?(?:--|==|-\.))\s+([^-=.|>][^|]*?)\s+(--+>?|==+>?|\.+->?)\s*/;
  const FLOW_MAX_NODES = 60;

  function flowLabel(raw) {
    const text = raw.trim().replace(/^"([\s\S]*)"$/, "$1").replace(/&quot;|#quot;/g, "\"").replace(/&amp;/g, "&").replace(/&lt;/g, "<").replace(/&gt;/g, ">");
    return text.split(/<br\s*\/?>|\\n/i).map((line) => line.replace(/<\/?(?:b|i|strong|em|small)>|\*\*/gi, "").trim()).filter(Boolean);
  }

  /* `{nodes, links, vertical}`, or null when a line is no part of a simple flowchart. */
  function parseFlowchart(source) {
    const nodes = new Map();
    const links = [];
    const groups = [];
    const named = new Map();
    let vertical = null;
    const readNode = (state) => {
      const id = /^\s*([\p{L}\p{N}_][\p{L}\p{N}_.]*(?:-(?![-.>])[\p{L}\p{N}_.]+)*)/u.exec(state.rest);
      if (!id) return null;
      state.rest = state.rest.slice(id[0].length);
      const known = nodes.get(id[1]) || { id: id[1], lines: [id[1]], group: groups.at(-1) || "" };
      const shape = /^(\[\(|\[\[|\(\[|\(\(|\{\{|\[\/|\[|\(|\{|>)/.exec(state.rest);
      if (shape) {
        const close = { "[(": ")]", "[[": "]]", "([": "])", "((": "))", "{{": "}}", "[/": "/]", "[": "]", "(": ")", "{": "}", ">": "]" }[shape[1]];
        const from = shape[1].length;
        const quoted = state.rest[from] === "\"";
        const end = quoted ? state.rest.indexOf(`"${close}`, from + 1) + 1 : state.rest.indexOf(close, from);
        if (end < from + 1) return null;
        known.lines = flowLabel(state.rest.slice(from, end));
        known.round = shape[1] !== "[" && shape[1] !== "[[";
        state.rest = state.rest.slice(end + close.length);
      }
      state.rest = state.rest.replace(/^:::[\w-]+/, "");
      if (!known.lines.length) known.lines = [known.id];
      nodes.set(known.id, known);
      return known.id;
    };
    const readNodes = (state) => {
      const all = [];
      do {
        const id = readNode(state);
        if (!id) return null;
        all.push(id);
        const more = /^\s*&/.exec(state.rest);
        if (!more) return all;
        state.rest = state.rest.slice(more[0].length);
      } while (true);
    };
    for (const raw of source.split(/\n|;(?=\s*(?:\n|$))/)) {
      const line = raw.trim();
      if (!line || line.startsWith("%%") || /^(classDef|class|style|linkStyle|direction)\b/.test(line)) continue;
      if (vertical === null) {
        const head = /^(?:flowchart|graph)(?:\s+(LR|RL|TD|TB|BT))?$/.exec(line);
        if (!head) return null;
        vertical = /^T|^B/.test(head[1] || "TD");
        continue;
      }
      const group = /^subgraph\s+(.+)$/.exec(line);
      if (group) {
        const titled = /^([^\s[]+)\s*\[(.+)\]$/.exec(group[1]);
        const title = flowLabel(titled ? titled[2] : group[1]).join(" ");
        named.set(titled ? titled[1] : title, { lines: [title], group: groups.at(-1) || "" });
        groups.push(title);
        continue;
      }
      if (line === "end") {
        if (!groups.length) return null;
        groups.pop();
        continue;
      }
      const state = { rest: line };
      let from = readNodes(state);
      if (!from) return null;
      while (state.rest.trim()) {
        const worded = FLOW_TEXT_LINK.exec(state.rest);
        const plain = worded ? null : FLOW_LINK.exec(state.rest);
        if (!worded && !plain) return null;
        state.rest = state.rest.slice((worded || plain)[0].length);
        const mark = worded ? worded[1] + worded[3] : plain[1];
        const to = readNodes(state);
        if (!to) return null;
        const link = { lines: flowLabel((worded ? worded[2] : plain[2]) || ""), dashed: mark.includes("."), arrow: mark.includes(">"), both: mark.startsWith("<") };
        for (const a of from) for (const b of to) links.push({ from: a, to: b, ...link });
        from = to;
      }
    }
    if (groups.length || !nodes.size || nodes.size > FLOW_MAX_NODES) return null;
    // An arrow can start or end at a whole group. Its box carries the title of the group, not its short id.
    nodes.forEach((node) => node.lines[0] === node.id && Object.assign(node, named.get(node.id)));
    return { nodes: [...nodes.values()], links, vertical };
  }

  function flowWrap(text, room) {
    const width = (s) => [...s].reduce((sum, c) => sum + (/[\u1100-\uffff]/.test(c) ? 2 : 1), 0);
    const out = [""];
    // Long names of resources break after a hyphen, a slash or a dot.
    for (const word of text.split(/(?<=[\s\-/.,_])/)) {
      let rest = word;
      if (width(out.at(-1) + rest.trimEnd()) > room && out.at(-1)) out.push("");
      while (width(rest.trimEnd()) > room) {
        let cut = rest.length;
        while (width(rest.slice(0, cut)) > room) cut -= 1;
        out[out.length - 1] = rest.slice(0, cut);
        out.push("");
        rest = rest.slice(cut);
      }
      out[out.length - 1] += rest;
    }
    return out.map((line) => line.trim()).filter(Boolean);
  }

  /* Places every node: the first axis is its distance from the start, the second its order there. */
  function layoutFlowchart(chart) {
    const at = new Map(chart.nodes.map((node) => [node.id, { ...node, rank: 0 }]));
    const next = new Map(chart.nodes.map((node) => [node.id, []]));
    chart.links.forEach((link) => link.from !== link.to && next.get(link.from).push(link.to));
    // A link back to something earlier in its own path must not push the ranks up for ever.
    const state = new Map();
    const order = [];
    const visit = (id) => {
      state.set(id, 1);
      next.set(id, next.get(id).filter((to) => state.get(to) !== 1));
      next.get(id).forEach((to) => !state.has(to) && visit(to));
      state.set(id, 2);
      order.unshift(id);
    };
    chart.nodes.forEach((node) => !state.has(node.id) && visit(node.id));
    order.forEach((id) => next.get(id).forEach((to) => { at.get(to).rank = Math.max(at.get(to).rank, at.get(id).rank + 1); }));

    const ranks = [];
    at.forEach((node) => (ranks[node.rank] ||= []).push(node));
    const spot = () => new Map(ranks.flatMap((rank) => rank.map((node, i) => [node.id, i - (rank.length - 1) / 2])));
    const near = new Map(chart.nodes.map((node) => [node.id, []]));
    chart.links.forEach((link) => { near.get(link.from).push(link.to); near.get(link.to).push(link.from); });
    for (let round = 0; round < 6; round += 1) {
      const place = spot();
      const wish = (node) => {
        const all = near.get(node.id).map((id) => place.get(id));
        return all.length ? all.reduce((a, b) => a + b, 0) / all.length : place.get(node.id);
      };
      ranks.forEach((rank) => rank.sort((a, b) => wish(a) - wish(b)));
    }
    const W = 184;
    at.forEach((node) => {
      node.text = node.lines.flatMap((line, i) => flowWrap(line, 25).map((t) => ({ t, strong: i === 0 })));
      node.head = node.group ? flowWrap(node.group, 28) : [];
      node.w = W;
      node.h = 20 + node.text.length * 16 + (node.head.length ? 4 + node.head.length * 11 : 0);
    });
    const [rankGap, gap] = [chart.links.some((link) => link.lines.length) ? 116 : 64, 18];
    const across = (rank) => rank.reduce((sum, node) => sum + (chart.vertical ? node.w : node.h) + gap, -gap);
    const widest = Math.max(...ranks.map(across));
    let along = 12;
    ranks.forEach((rank) => {
      let side = 12 + (widest - across(rank)) / 2;
      const deep = Math.max(...rank.map((node) => (chart.vertical ? node.h : node.w)));
      rank.forEach((node) => {
        [node.x, node.y] = chart.vertical ? [side, along + (deep - node.h) / 2] : [along, side];
        side += (chart.vertical ? node.w : node.h) + gap;
      });
      along += deep + (chart.vertical ? Math.min(rankGap, 72) : rankGap);
    });
    const all = [...at.values()];
    return { at, width: Math.max(...all.map((n) => n.x + n.w)) + 12, height: Math.max(...all.map((n) => n.y + n.h)) + 12 };
  }

  /* The middle of a label on its curve: the first place that covers no box and no other label. */
  function flowLabelSpot([p0, p1, p2, p3], width, height, taken) {
    const on = (t, i) => (1 - t) ** 3 * p0[i] + 3 * (1 - t) ** 2 * t * p1[i] + 3 * (1 - t) * t * t * p2[i] + t ** 3 * p3[i];
    const spots = [0.5, 0.4, 0.6, 0.3, 0.7, 0.2, 0.8, 0.12, 0.88].map((t) => [on(t, 0), on(t, 1)]);
    const free = ([x, y]) => taken.every((r) => x + width / 2 <= r.x || r.x + r.w <= x - width / 2 || y + height / 2 <= r.y || r.y + r.h <= y - height / 2);
    const [x, y] = spots.find(free) || spots[0];
    taken.push({ x: x - width / 2, y: y - height / 2, w: width, h: height });
    return [x, y];
  }
  // </flowchart>

  let flowSeq = 0;

  function svgEl(tag, attrs, children) {
    const node = document.createElementNS("http://www.w3.org/2000/svg", tag);
    Object.entries(attrs || {}).forEach(([key, value]) => node.setAttribute(key, String(value)));
    [].concat(children || []).forEach((child) => node.append(child));
    return node;
  }

  /* The drawing as an element, or null when the text is no flowchart that can be drawn. */
  function drawFlowchart(source) {
    const chart = parseFlowchart(source);
    if (!chart) return null;
    const { at, width, height } = layoutFlowchart(chart);
    const marker = `flow-arrow-${(flowSeq += 1)}`;
    const lines = [];
    const labels = [];
    const taken = [...at.values()].map(({ x, y, w, h }) => ({ x, y, w, h }));
    chart.links.forEach((link) => {
      const [a, b] = [at.get(link.from), at.get(link.to)];
      if (a === b) return;
      const forward = b.rank > a.rank;
      let curve;
      if (chart.vertical) {
        const [x1, y1, x2, y2] = [a.x + a.w / 2, forward ? a.y + a.h : a.y, b.x + b.w / 2, forward ? b.y : b.y + b.h];
        const bend = (y2 - y1) / 2;
        curve = [[x1, y1], [x1, y1 + bend], [x2, y2 - bend], [x2, y2]];
      } else {
        const [x1, y1, x2, y2] = [forward ? a.x + a.w : a.x, a.y + a.h / 2, forward ? b.x : b.x + b.w, b.y + b.h / 2];
        const bend = (x2 - x1) / 2;
        curve = [[x1, y1], [x1 + bend, y1], [x2 - bend, y2], [x2, y2]];
      }
      const ends = { class: `chat-diagram-link${link.dashed ? " is-dashed" : ""}`, d: `M${curve[0].join(" ")}C${curve.slice(1).map((p) => p.join(" ")).join(" ")}` };
      if (link.arrow) ends["marker-end"] = `url(#${marker})`;
      if (link.both) ends["marker-start"] = `url(#${marker})`;
      lines.push(svgEl("path", ends));
      const words = link.lines.flatMap((line) => flowWrap(line, 16));
      if (words.length) {
        const mid = flowLabelSpot(curve, 90, words.length * 13 + 2, taken);
        labels.push(svgEl("text", { class: "chat-diagram-label", "text-anchor": "middle" }, words.map((t, i) =>
          svgEl("tspan", { x: mid[0], y: mid[1] + 4 + (i - (words.length - 1) / 2) * 13 }, t))));
      }
    });
    const boxes = [...at.values()].map((node) => {
      let y = node.y + 10;
      const rows = node.head.map((t) => svgEl("tspan", { class: "chat-diagram-group", x: node.x + node.w / 2, y: (y += 11) }, t));
      if (rows.length) y += 4;
      node.text.forEach((line) => rows.push(svgEl("tspan", { class: line.strong ? "is-strong" : "", x: node.x + node.w / 2, y: (y += 16) - 2 }, line.t)));
      return svgEl("g", { class: "chat-diagram-node" }, [
        svgEl("rect", { x: node.x, y: node.y, width: node.w, height: node.h, rx: node.round ? 16 : 8 }),
        svgEl("text", { "text-anchor": "middle" }, rows),
      ]);
    });
    const arrow = svgEl("defs", null, svgEl("marker", { id: marker, viewBox: "0 0 8 8", refX: 7, refY: 4, markerWidth: 7, markerHeight: 7, orient: "auto-start-reverse" },
      svgEl("path", { class: "chat-diagram-arrow", d: "M0 0L8 4L0 8Z" })));
    const words = chart.links.map((link) => `${at.get(link.from).lines[0]} → ${at.get(link.to).lines[0]}`).join(", ");
    return el("div", { className: "chat-diagram", tabindex: "0", role: "img", "aria-label": `${tUi("구성도", "Diagram")}: ${words}`.slice(0, 900) },
      svgEl("svg", { viewBox: `0 0 ${width} ${height}`, width, height, "aria-hidden": "true" }, [arrow, ...lines, ...boxes, ...labels]));
  }

