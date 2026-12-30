// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

import { useEffect, useMemo, useRef, useState } from "preact/hooks";
import { formatNumber, t } from "../routes/i18n/ontology";
import {
  ONTOLOGY_EDGE_KINDS,
  ontologyKnowledgeGraphSummary,
  ontologyKnowledgeRelationship,
  type OntologyKnowledgeEdgeKind,
  type OntologyKnowledgeGraph,
  type OntologyKnowledgeNode,
} from "./ontology-knowledge-graph.model";
import { ONTOLOGY_NODE_STYLES } from "./ontology-knowledge-graph.renderer";
import { Tooltip } from "./tooltip";
import {
  ontologyKnowledgeKeyboardCommand,
  useOntologyKnowledgeGraphController,
} from "./use-ontology-knowledge-graph-controller";

export function OntologyKnowledgeGraphExplorer({ graph }: { readonly graph: OntologyKnowledgeGraph }) {
  const shellRef = useRef<HTMLElement>(null);
  const searchRef = useRef<HTMLInputElement>(null);
  const [selectedId, setSelectedId] = useState<string | null>(null);
  const [query, setQuery] = useState("");
  const [fullscreen, setFullscreen] = useState(false);
  const [enabledEdges, setEnabledEdges] = useState<ReadonlySet<OntologyKnowledgeEdgeKind>>(
    () => new Set(ONTOLOGY_EDGE_KINDS),
  );
  const summary = useMemo(() => ontologyKnowledgeGraphSummary(graph), [graph]);
  const selected = graph.nodes.find((node) => node.id === selectedId) ?? null;
  const relationships = selected
    ? graph.edges.filter((edge) => edge.source === selected.id || edge.target === selected.id)
    : [];
  const controller = useOntologyKnowledgeGraphController({
    graph,
    selectedId,
    enabledEdges,
    onSelect: setSelectedId,
  });
  const focusNode = (id: string) => {
    setSelectedId(id);
    controller.focusNode(id);
  };

  useEffect(() => {
    const sync = () => setFullscreen(document.fullscreenElement === shellRef.current);
    document.addEventListener("fullscreenchange", sync);
    return () => document.removeEventListener("fullscreenchange", sync);
  }, []);

  const findNode = () => {
    const normalized = searchRef.current?.value.trim().toLowerCase() ?? "";
    if (!normalized) return;
    const match = graph.nodes.find((node) => node.label.toLowerCase() === normalized)
      ?? graph.nodes.find((node) => node.label.toLowerCase().includes(normalized));
    if (match) focusNode(match.id);
  };
  const toggleEdge = (kind: OntologyKnowledgeEdgeKind, checked: boolean) => {
    setEnabledEdges((current) => {
      const next = new Set(current);
      if (checked) next.add(kind); else next.delete(kind);
      return next;
    });
  };
  const toggleFullscreen = async () => {
    const shell = shellRef.current;
    if (!shell) return;
    if (document.fullscreenElement) await document.exitFullscreen();
    else await shell.requestFullscreen({ navigationUI: "hide" });
    window.setTimeout(controller.fit, 30);
  };
  const handleCanvasKeyDown = (event: KeyboardEvent) => {
    const command = ontologyKnowledgeKeyboardCommand(event.key);
    if (command === null) return;
    event.preventDefault();
    if (command === "fit") controller.fit();
    else if (command === "zoom-in") controller.zoomIn();
    else if (command === "zoom-out") controller.zoomOut();
    else if (command === "pan-up") controller.panBy(0, 36);
    else if (command === "pan-down") controller.panBy(0, -36);
    else if (command === "pan-left") controller.panBy(36, 0);
    else controller.panBy(-36, 0);
  };

  return (
    <section class="ontology-knowledge-shell" ref={shellRef} aria-label={t("ontology.map.explorerLabel")}>
      <div class="ontology-knowledge-toolbar">
        <div class="ontology-knowledge-tools">
          <label>
            <span class="sr-only">{t("ontology.map.search")}</span>
            <input
              role="combobox"
              aria-autocomplete="list"
              aria-controls="ontology-knowledge-node-list"
              ref={searchRef}
              type="search"
              list="ontology-knowledge-node-list"
              value={query}
              placeholder={t("ontology.map.searchPlaceholder")}
              aria-label={t("ontology.map.search")}
              onInput={(event) => setQuery(event.currentTarget.value)}
              onKeyDown={(event) => { if (event.key === "Enter") findNode(); }}
            />
          </label>
          <datalist id="ontology-knowledge-node-list">
            {graph.nodes.map((node) => <option key={node.id} value={node.label} />)}
          </datalist>
          <button type="button" onClick={findNode}>{t("ontology.map.find")}</button>
          <Tooltip content={t("ontology.map.zoomIn")}>
            <button type="button" class="is-icon" onClick={controller.zoomIn} aria-label={t("ontology.map.zoomIn")}>+</button>
          </Tooltip>
          <Tooltip content={t("ontology.map.zoomOut")}>
            <button type="button" class="is-icon" onClick={controller.zoomOut} aria-label={t("ontology.map.zoomOut")}>-</button>
          </Tooltip>
          <button type="button" onClick={() => { controller.fit(); setSelectedId(null); }}>{t("ontology.map.fit")}</button>
          <button type="button" onClick={() => void toggleFullscreen()} aria-pressed={fullscreen}>
            {t(fullscreen ? "ontology.map.exitFullscreen" : "ontology.map.fullscreen")}
          </button>
        </div>
        <div class="ontology-knowledge-filters" aria-label={t("ontology.map.relationshipFilters")}>
          {ONTOLOGY_EDGE_KINDS.map((kind) => (
            <label key={kind} for={`ontology-edge-filter-${kind}`}>
              <input
                id={`ontology-edge-filter-${kind}`}
                type="checkbox"
                checked={enabledEdges.has(kind)}
                onChange={(event) => toggleEdge(kind, event.currentTarget.checked)}
              />
              {t(`ontology.map.edgeKind.${kind}`)}
            </label>
          ))}
        </div>
      </div>

      <div class="ontology-knowledge-workbench">
        <div
          class="ontology-knowledge-viewport"
          ref={controller.viewportRef}
          role="region"
          aria-label={t("ontology.map.viewportLabel")}
        >
          <canvas
            ref={controller.canvasRef}
            role="img"
            tabIndex={0}
            onKeyDown={handleCanvasKeyDown}
            aria-label={t("ontology.map.canvasDescription", {
              nodes: summary.nodes,
              edges: summary.edges,
              selected: selected?.label ?? t("ontology.map.noSelection"),
            })}
          />
          <div class="ontology-knowledge-type-legend" aria-label={t("ontology.map.nodeTypeColors")}>
            {Object.entries(ONTOLOGY_NODE_STYLES).map(([kind, style]) => (
              <span key={kind}><i style={`background:${style.fill}`} />{t(`ontology.map.nodeKind.${kind}`)}</span>
            ))}
          </div>
          <div class="ontology-knowledge-overlay">
            <span><i class="is-small" />{t("ontology.map.lowDegree")}</span>
            <span><i class="is-large" />{t("ontology.map.highDegree")}</span>
            <span>{t("ontology.map.communityHint", { count: summary.communities })}</span>
          </div>
        </div>
        <KnowledgeInspector
          graph={graph}
          selected={selected}
          relationships={relationships}
          onFocus={focusNode}
        />
      </div>
      <footer class="ontology-knowledge-footer">
        <span>{t("ontology.map.footer")}</span>
        <code>{graph.generatedFrom}</code>
      </footer>
    </section>
  );
}

function KnowledgeInspector({
  graph,
  selected,
  relationships,
  onFocus,
}: {
  readonly graph: OntologyKnowledgeGraph;
  readonly selected: OntologyKnowledgeNode | null;
  readonly relationships: readonly OntologyKnowledgeGraph["edges"][number][];
  readonly onFocus: (id: string) => void;
}) {
  const summary = ontologyKnowledgeGraphSummary(graph);
  if (!selected) {
    return (
      <aside class="ontology-knowledge-inspector" aria-live="polite" aria-label={t("ontology.map.inspectorLabel")}>
        <span class="badge">{t("ontology.map.communityGraph")}</span>
        <h3>{t("ontology.map.catalogNodes", { count: formatNumber(summary.nodes) })}</h3>
        <p>{t("ontology.map.inspectorDefault", { count: summary.communities })}</p>
        <dl>
          <div><dt>{t("ontology.map.topHub")}</dt><dd><code>{summary.topHub?.label ?? "-"}</code> - {formatNumber(summary.topHub?.degree ?? 0)}</dd></div>
          <div><dt>{t("ontology.map.layout")}</dt><dd>{t("ontology.map.layoutValue")}</dd></div>
          <div><dt>{t("ontology.map.relationships")}</dt><dd>{formatNumber(summary.edges)}</dd></div>
          <div><dt>{t("ontology.map.interaction")}</dt><dd>{t("ontology.map.interactionValue")}</dd></div>
        </dl>
      </aside>
    );
  }
  const neighborIds = new Set([selected.id]);
  for (const edge of relationships) {
    neighborIds.add(edge.source);
    neighborIds.add(edge.target);
  }
  const nodesById = new Map(graph.nodes.map((node) => [node.id, node]));
  const directed = relationships.map((edge) => ({
    edge,
    relationship: ontologyKnowledgeRelationship(edge, selected.id, nodesById),
  }));
  const incoming = directed.filter((item) => item.relationship.direction === "incoming");
  const outgoing = directed.filter((item) => item.relationship.direction === "outgoing");
  return (
    <aside class="ontology-knowledge-inspector" aria-live="polite" aria-label={t("ontology.map.inspectorLabel")}>
      <span class="badge">{t("ontology.map.knowledgeNode")}</span>
      <h3><code>{selected.label}</code></h3>
      <p>{selected.detail}</p>
      <dl>
        <div><dt>{t("ontology.map.ontologyKind")}</dt><dd>{t(`ontology.map.nodeKind.${selected.kind}`)}</dd></div>
        <div><dt>{t("ontology.map.community")}</dt><dd>C{selected.community}</dd></div>
        <div><dt>{t("ontology.map.evidenceState")}</dt><dd>{t(selected.kind === "object_type" ? "ontology.map.declared" : "ontology.map.catalogBacked")}</dd></div>
        <div><dt>{t("ontology.map.degree")}</dt><dd>{formatNumber(selected.degree)}</dd></div>
        <div><dt>{t("ontology.map.relationships")}</dt><dd>{formatNumber(relationships.length)}</dd></div>
        <div><dt>{t("ontology.map.neighborhood")}</dt><dd>{formatNumber(neighborIds.size)}</dd></div>
      </dl>
      <KnowledgeRelationshipList title={t("ontology.common.outgoing")} items={outgoing} onFocus={onFocus} />
      <KnowledgeRelationshipList title={t("ontology.common.incoming")} items={incoming} onFocus={onFocus} />
    </aside>
  );
}

function KnowledgeRelationshipList({
  title,
  items,
  onFocus,
}: {
  readonly title: string;
  readonly items: readonly {
    readonly edge: OntologyKnowledgeGraph["edges"][number];
    readonly relationship: ReturnType<typeof ontologyKnowledgeRelationship>;
  }[];
  readonly onFocus: (id: string) => void;
}) {
  return (
    <section class="ontology-knowledge-direction">
      <h4>{title}</h4>
      {items.length === 0 ? <p>{t("ontology.semantic.none")}</p> : (
        <ul>
          {items.slice(0, 28).map(({ edge, relationship }) => (
            <li key={edge.id}>
              <button type="button" onClick={() => onFocus(relationship.otherId)}>
                {relationship.fromLabel} --{edge.label}--&gt; {relationship.toLabel}
              </button>
            </li>
          ))}
        </ul>
      )}
    </section>
  );
}
