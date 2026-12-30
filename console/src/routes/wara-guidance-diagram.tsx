// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

import { useLayoutEffect, useRef, useState } from "preact/hooks";
import { getLocale } from "../i18n";
import { t } from "./i18n/governance";
import { guidanceText, type WaraGuidance } from "./wara-guidance.model";
import { guidanceEdgeRoute, type EdgeRoute } from "./wara-guidance-routing";

type Diagram = WaraGuidance["diagram"];
interface Box { readonly x: number; readonly y: number; readonly width: number; readonly height: number }
interface Geometry { readonly width: number; readonly height: number; readonly boxes: Readonly<Record<string, Box>> }

export function guidanceNodePresentation(diagram: Diagram, node: Diagram["nodes"][number], locale: string) {
  const detail = guidanceText(node.detail, locale);
  const readingWidth = Array.from(detail).reduce((width, character) => width + (/[\p{Script=Hangul}\p{Script=Han}\u3040-\u30ff]/u.test(character) ? 2 : 1), 0);
  const fullExplanation = readingWidth > 140;
  const relationship = diagram.edges.find((edge) => edge.to === node.id) ?? diagram.edges.find((edge) => edge.from === node.id);
  return {
    fullExplanation,
    primaryDetail: fullExplanation && relationship ? guidanceText(relationship.label, locale) : detail,
    detail,
  };
}

export function guidanceColumns(diagram: Diagram): readonly (readonly Diagram["nodes"][number][])[] {
  const ranks = new Map(diagram.nodes.map((node) => [node.id, 0]));
  // Conditional forward branches participate in layout; feedback cannot collapse the main flow.
  const flow = diagram.edges.filter((edge) => edge.style === "solid");
  for (const edge of diagram.edges.filter((item) => item.style === "dashed")) {
    const visited = new Set<string>();
    const reaches = (id: string): boolean => {
      if (id === edge.from) return true;
      if (visited.has(id)) return false;
      visited.add(id);
      return flow.some((item) => item.from === id && reaches(item.to));
    };
    if (!reaches(edge.to)) flow.push(edge);
  }
  for (let pass = 0; pass < diagram.nodes.length; pass += 1) {
    let changed = false;
    for (const edge of flow) {
      const next = Math.min(2, (ranks.get(edge.from) ?? 0) + 1);
      if (next > (ranks.get(edge.to) ?? 0)) { ranks.set(edge.to, next); changed = true; }
    }
    if (!changed) break;
  }
  for (const node of diagram.nodes) {
    const targets = flow.filter((edge) => edge.from === node.id).map((edge) => ranks.get(edge.to) ?? 0);
    if (targets.length > 0) ranks.set(node.id, Math.max(ranks.get(node.id) ?? 0, Math.min(...targets) - 1));
  }
  const rank2Ids = diagram.nodes.filter((node) => ranks.get(node.id) === 2).map((node) => node.id);
  for (const id of rank2Ids) {
    const hasForwardOut = flow.some((edge) => edge.from === id);
    const rank2Sources = flow.filter((edge) => edge.to === id && ranks.get(edge.from) === 2).map((edge) => edge.from);
    if (!hasForwardOut && rank2Sources.length > 0 && (rank2Sources.length >= 2 || diagram.nodes[0]?.id === "subject")) {
      ranks.set(id, 3);
    }
  }
  return [0, 1, 2, 3].map((rank) => diagram.nodes.filter((node) => ranks.get(node.id) === rank)).filter((column) => column.length > 0);
}

function routeEdges(diagram: Diagram, boxes: Readonly<Record<string, Box>>, canvasBottom: number): readonly (EdgeRoute | null)[] {
  const centerY = (id: string) => {
    const box = boxes[id];
    return box ? box.y + box.height / 2 : 0;
  };
  const isStackedPair = (fromId: string, toId: string) => {
    const a = boxes[fromId];
    const b = boxes[toId];
    return Boolean(a && b && a.x < b.x + b.width && b.x < a.x + a.width);
  };
  let topRank = 0;
  let bottomRank = 0;
  let leftRank = 0;
  return diagram.edges.map((edge) => {
    const from = boxes[edge.from];
    const to = boxes[edge.to];
    if (!from || !to) return null;
    const stacked = isStackedPair(edge.from, edge.to);
    const outgoing = diagram.edges
      .filter((item) => item.from === edge.from && isStackedPair(item.from, item.to) === stacked)
      .sort((a, b) => centerY(a.to) - centerY(b.to));
    const incoming = diagram.edges
      .filter((item) => item.to === edge.to && isStackedPair(item.from, item.to) === stacked)
      .sort((a, b) => centerY(a.from) - centerY(b.from));
    const route = guidanceEdgeRoute(from, to, {
      startPort: (outgoing.indexOf(edge) + 1) / (outgoing.length + 1),
      endPort: (incoming.indexOf(edge) + 1) / (incoming.length + 1),
      topRank, bottomRank, leftRank, canvasBottom,
      obstacles: Object.entries(boxes).filter(([id]) => id !== edge.from && id !== edge.to).map(([, box]) => box),
    });
    if (route.detour === "top") topRank += 1;
    if (route.detour === "bottom") bottomRank += 1;
    if (route.detour === "left") leftRank += 1;
    return route;
  });
}

export function WaraGuidanceDiagram({ diagram, expanded, onExpand }: {
  readonly diagram: Diagram;
  readonly expanded: boolean;
  readonly onExpand: () => void;
}) {
  const rootRef = useRef<HTMLDivElement>(null);
  const explanationsRef = useRef<HTMLElement>(null);
  const [geometry, setGeometry] = useState<Geometry | null>(null);
  const locale = getLocale();
  const columns = guidanceColumns(diagram);
  const marker = `wara-arrow-${diagram.id}`;
  const extendedNodes = diagram.nodes.filter((node) => guidanceNodePresentation(diagram, node, locale).fullExplanation);
  const explanationsId = `${diagram.id}-explanations`;
  const columnById = new Map(columns.flatMap((column, index) => column.map((node) => [node.id, index] as const)));
  const longEdges = diagram.edges.filter((edge) => {
    const distance = (columnById.get(edge.to) ?? 0) - (columnById.get(edge.from) ?? 0);
    return distance > 1 || distance < 0;
  });
  const gutter = 24 + diagram.edges.length * 8;
  const routes = geometry ? routeEdges(diagram, geometry.boxes, geometry.height) : [];

  function openExplanation(nodeId: string): void {
    const explanations = explanationsRef.current;
    if (!explanations) return;
    const target = explanations.querySelector<HTMLElement>(`[data-guidance-explanation="${nodeId}"]`);
    target?.focus({ preventScroll: true });
    target?.scrollIntoView({ block: "start" });
  }
  useLayoutEffect(() => {
    const root = rootRef.current;
    if (!root) return;
    const measure = () => {
      const origin = root.getBoundingClientRect();
      const boxes = Object.fromEntries(Array.from(root.querySelectorAll<HTMLElement>("[data-guidance-node]")).map((node) => {
        const box = node.getBoundingClientRect();
        return [node.dataset["guidanceNode"], { x: box.left - origin.left, y: box.top - origin.top, width: box.width, height: box.height }];
      }));
      setGeometry({ width: root.clientWidth, height: root.clientHeight, boxes });
    };
    const observer = new ResizeObserver(measure);
    observer.observe(root);
    root.querySelectorAll("[data-guidance-node]").forEach((node) => observer.observe(node));
    measure();
    return () => observer.disconnect();
  }, [diagram, locale]);

  return (
    <>
    <figure class="wara-guidance-figure" aria-labelledby={`${diagram.id}-title`} aria-describedby={`${diagram.id}-description`}>
      <header class="wara-guidance-figure-head">
        <div><p class="wara-guidance-eyebrow">{t("governance.rules.wara.guidance.referenceFigure")}</p><h4 id={`${diagram.id}-title`}>{guidanceText(diagram.title, locale)}</h4></div>
        <button type="button" class="btn" aria-pressed={expanded} onClick={onExpand}>{t(`governance.rules.wara.guidance.${expanded ? "compact" : "expand"}`)}</button>
      </header>
      <div class="wara-guidance-graph" ref={rootRef} style={{ "--guidance-columns": columns.length, "--guidance-gap": columns.length >= 4 ? "52px" : "72px", "--guidance-gutter": `${gutter}px`, "--guidance-top": `${24 + longEdges.length * 8}px` }}>
        {geometry ? <svg class="wara-guidance-connectors" viewBox={`0 0 ${geometry.width} ${geometry.height}`} width={geometry.width} height={geometry.height} aria-hidden="true" role="presentation" focusable="false">
          <defs><marker id={marker} viewBox="0 0 10 10" refX="8.5" refY="5" markerWidth="6.5" markerHeight="6.5" orient="auto-start-reverse"><path d="M 1 1.25 L 9 5 L 1 8.75 L 2.6 5 z" fill="currentColor" /></marker></defs>
          {diagram.edges.map((edge, index) => {
            const route = routes[index];
            return route ? <g key={`${edge.from}-${edge.to}-${index}`}>
            <path data-guidance-edge={edge.style} data-edge-from={edge.from} data-edge-to={edge.to} d={route.path} fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-dasharray={edge.style === "dashed" ? "5 5" : undefined} marker-end={`url(#${marker})`} />
            <text class="wara-guidance-edge-number" x={route.labelX} y={route.labelY} text-anchor="middle">{index + 1}</text>
            </g> : null;
          })}
        </svg> : null}
        {columns.map((column, index) => <div class="wara-guidance-graph-column" key={index}>
          {column.map((node) => {
            const presentation = guidanceNodePresentation(diagram, node, locale);
            return <div key={node.id} class="wara-guidance-node" data-guidance-node={node.id} data-role={node.role}>
            <span class="wara-guidance-node-role sr-only">{t(`governance.rules.wara.guidance.role.${node.role}`)}</span>
            <strong>{guidanceText(node.label, locale)}</strong>
            <p>{presentation.primaryDetail}</p>
            {presentation.fullExplanation ? <button type="button" class="wara-guidance-node-more" aria-controls={explanationsId} onClick={() => openExplanation(node.id)}>{t("governance.rules.wara.guidance.fullExplanation")}</button> : null}
          </div>;
          })}
        </div>)}
      </div>
      <figcaption>
        <p id={`${diagram.id}-description`}>{guidanceText(diagram.description, locale)}</p>
        <p class="wara-guidance-legend">
          <span class="wara-guidance-legend-solid">{t("governance.rules.wara.guidance.legendConnection")}</span>
          {diagram.edges.some((edge) => edge.style === "dashed") ? <span class="wara-guidance-legend-dashed">{t("governance.rules.wara.guidance.legendConditional")}</span> : null}
          <span class="wara-guidance-legend-number">{t("governance.rules.wara.guidance.legendNumbers")}</span>
        </p>
      </figcaption>
    </figure>
        {extendedNodes.length > 0 ? <section id={explanationsId} class="wara-guidance-explanations" ref={explanationsRef} aria-labelledby={`${explanationsId}-title`}>
          <h3 id={`${explanationsId}-title`}>{t("governance.rules.wara.guidance.fullExplanations")}</h3>
          <dl>{extendedNodes.map((node) => <div key={node.id}>
            <dt>{guidanceText(node.label, locale)}</dt>
            <dd tabIndex={-1} data-guidance-explanation={node.id}>{guidanceText(node.detail, locale)}</dd>
          </div>)}</dl>
        </section> : null}
        <details class="wara-guidance-relationships" open>
          <summary>{t("governance.rules.wara.guidance.relationships")}</summary>
          <ol>{diagram.edges.map((edge, index) => <li key={index}>
            <strong>{guidanceText(diagram.nodes.find((node) => node.id === edge.from)!.label, locale)}</strong>
            {" → "}<strong>{guidanceText(diagram.nodes.find((node) => node.id === edge.to)!.label, locale)}</strong>
            {`: ${guidanceText(edge.label, locale)} (${t(`governance.rules.wara.guidance.${edge.style === "dashed" ? "conditional" : "connection"}`)})`}
          </li>)}</ol>
        </details>
    </>
  );
}
