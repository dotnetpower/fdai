/** Multi-pack vector icon catalog (Azure, K8s, Fluent, Lucide, CNCF, Security) & Architecture Diagram Builder Presets (Items 66-67). */

export const ICON_PACKS = Object.freeze({
  azure: [
    { id: "azure:aca", label: "Container Apps", tags: ["compute", "container", "azure"], path: "M4 8L12 3l8 5v8l-8 5-8-5V8zm8 1v10M4 8l8 5 8-5" },
    { id: "azure:aks", label: "Kubernetes Service", tags: ["k8s", "cluster", "azure"], path: "M12 2l8 4.5v9L12 20l-8-4.5v-9L12 2zm0 5v10m-5-7l10 4m0-4L7 14" },
    { id: "azure:openai", label: "Azure OpenAI", tags: ["ai", "llm", "foundry"], path: "M12 3a6 6 0 0 1 6 6v2a6 6 0 0 1-6 6 6 6 0 0 1-6-6V9a6 6 0 0 1 6-6zm-3 8h6m-3-3v6" },
    { id: "azure:postgres", label: "PostgreSQL", tags: ["db", "sql", "storage"], path: "M5 6c0-1.7 3.1-3 7-3s7 1.3 7 3v12c0 1.7-3.1 3-7 3s-7-1.3-7-3V6zm0 4c0 1.7 3.1 3 7 3s7-1.3 7-3" },
    { id: "azure:keyvault", label: "Key Vault", tags: ["security", "secret", "kms"], path: "M12 3l7 4v5c0 4.5-3 8-7 9-4-1-7-4.5-7-9V7l7-4zm0 5a2 2 0 1 0 0 4v3" },
    { id: "azure:monitor", label: "Azure Monitor", tags: ["telemetry", "metrics", "sre"], path: "M3 16l4-5 4 3 5-7 5 4" },
  ],
  kubernetes: [
    { id: "k8s:pod", label: "Pod", tags: ["workload", "k8s"], path: "M12 3l7 4v8l-7 4-7-4V7l7-4z" },
    { id: "k8s:ing", label: "Ingress", tags: ["network", "gateway", "k8s"], path: "M3 12h12m-4-4l4 4-4 4M19 5v14" },
    { id: "k8s:svc", label: "Service", tags: ["network", "lb", "k8s"], path: "M4 6h16v4H4zm0 8h16v4H4zm8-4v4" },
  ],
  fluent: [
    { id: "fluent:shield", label: "Shield Check", tags: ["security", "policy", "guard"], path: "M12 3l7 3v6c0 4.4-3 7.8-7 9-4-1.2-7-4.6-7-9V6l7-3zm-3 9l2 2 4-4" },
    { id: "fluent:sparkle", label: "AI Insight", tags: ["ai", "copilot", "smart"], path: "M12 2l2.5 7.5L22 12l-7.5 2.5L12 22l-2.5-7.5L2 12l7.5-2.5L12 2z" },
    { id: "fluent:pulse", label: "Health Pulse", tags: ["sre", "slo", "health"], path: "M2 12h4l3-7 4 14 3-7h6" },
  ],
  lucide: [
    { id: "lucide:layers", label: "Layers", tags: ["stack", "architecture"], path: "M12 2L2 7l10 5 10-5-10-5zM2 12l10 5 10-5M2 17l10 5 10-5" },
    { id: "lucide:lock", label: "Zero Trust Lock", tags: ["security", "auth"], path: "M6 10h12v10H6zm2 0V7a4 4 0 0 1 8 0v3" },
    { id: "lucide:cpu", label: "Compute Engine", tags: ["cpu", "node", "runtime"], path: "M7 7h10v10H7zm2-4v4m6-4v4m-6 10v4m6-4v4M3 9h4m-4 6h4m10-6h4m-4 6h4" },
  ],
  cncf: [
    { id: "cncf:prometheus", label: "Prometheus", tags: ["metrics", "observability"], path: "M12 3a9 9 0 1 0 0 18 9 9 0 0 0 0-18zm-4 12h8m-6-4l2-4 2 4" },
    { id: "cncf:otel", label: "OpenTelemetry", tags: ["traces", "logs", "metrics"], path: "M5 17l7-12 7 12H5zm7-7v4" },
  ],
  "security-network": [
    { id: "sec:firewall", label: "WAF / Firewall", tags: ["network", "firewall", "perimeter"], path: "M3 5h18v14H3zm0 5h18M3 15h18M9 5v5m6 0v5m-6 0v4" },
    { id: "sec:vnet", label: "Hub-Spoke VNet", tags: ["vnet", "peering", "network"], path: "M12 12m-3 0a3 3 0 1 0 6 0 3 3 0 1 0-6 0M4 4l6 6m10-6l-6 6M4 20l6-6m10 6l-6-6" },
  ],
});

export function searchIcons(query = "", pack = "all") {
  const q = String(query ?? "").trim().toLowerCase();
  const packs = pack && pack !== "all" && ICON_PACKS[pack] ? [[pack, ICON_PACKS[pack]]] : Object.entries(ICON_PACKS);
  const results = [];
  for (const [packName, items] of packs) {
    for (const item of items) {
      if (!q || item.id.toLowerCase().includes(q) || item.label.toLowerCase().includes(q) || item.tags.some((t) => t.includes(q))) {
        results.push({ ...item, pack: packName });
      }
    }
  }
  return results;
}

export const ARCHITECTURE_PRESETS = Object.freeze({
  aca: {
    id: "aca",
    name: "Azure Container Apps Microservices",
    nodes: [
      { id: "ingress", label: "Managed Ingress", x: 1.0, y: 2.8, w: 2.2, h: 1.0, color: "0EA5E9" },
      { id: "api", label: "Core Control Plane", x: 4.1, y: 2.1, w: 2.6, h: 1.0, color: "2563EB" },
      { id: "worker", label: "Autonomous Worker", x: 4.1, y: 3.6, w: 2.6, h: 1.0, color: "6366F1" },
      { id: "db", label: "PostgreSQL Flexible", x: 7.8, y: 2.8, w: 2.5, h: 1.0, color: "10B981" },
    ],
    edges: [["ingress", "api"], ["api", "worker"], ["api", "db"], ["worker", "db"]],
  },
  aks: {
    id: "aks",
    name: "AKS Multi-Cluster Control Plane",
    nodes: [
      { id: "fd", label: "Front Door / WAF", x: 0.9, y: 2.8, w: 2.2, h: 1.0, color: "0EA5E9" },
      { id: "aks1", label: "AKS Primary Pool", x: 4.0, y: 2.0, w: 2.6, h: 1.0, color: "2563EB" },
      { id: "aks2", label: "AKS DR Pool", x: 4.0, y: 3.7, w: 2.6, h: 1.0, color: "1D4ED8" },
      { id: "obs", label: "OTel + Monitor", x: 7.7, y: 2.8, w: 2.5, h: 1.0, color: "F59E0B" },
    ],
    edges: [["fd", "aks1"], ["fd", "aks2"], ["aks1", "obs"], ["aks2", "obs"]],
  },
  "hub-spoke": {
    id: "hub-spoke",
    name: "Enterprise Hub-and-Spoke VNet",
    nodes: [
      { id: "hub", label: "Security Hub VNet", x: 4.6, y: 2.0, w: 3.0, h: 1.0, color: "0F172A" },
      { id: "sp1", label: "Prod Spoke (50+ Subs)", x: 1.2, y: 4.1, w: 2.8, h: 1.0, color: "2563EB" },
      { id: "sp2", label: "Data Spoke", x: 4.7, y: 4.1, w: 2.8, h: 1.0, color: "10B981" },
      { id: "sp3", label: "Shared Ops Spoke", x: 8.2, y: 4.1, w: 2.8, h: 1.0, color: "8B5CF6" },
    ],
    edges: [["hub", "sp1"], ["hub", "sp2"], ["hub", "sp3"]],
  },
  "zero-trust": {
    id: "zero-trust",
    name: "Zero-Trust Identity & Policy Guard",
    nodes: [
      { id: "idp", label: "Entra ID / OIDC", x: 1.0, y: 2.8, w: 2.3, h: 1.0, color: "0EA5E9" },
      { id: "opa", label: "OPA Policy Gate", x: 4.1, y: 2.8, w: 2.4, h: 1.0, color: "EF4444" },
      { id: "exec", label: "Guarded Executor", x: 7.3, y: 2.8, w: 2.4, h: 1.0, color: "2563EB" },
      { id: "audit", label: "Two-Phase Audit", x: 10.3, y: 2.8, w: 2.1, h: 1.0, color: "10B981" },
    ],
    edges: [["idp", "opa"], ["opa", "exec"], ["exec", "audit"]],
  },
  "event-driven": {
    id: "event-driven",
    name: "Event-Driven Telemetry Bus",
    nodes: [
      { id: "src", label: "Azure Activity / Metrics", x: 1.0, y: 2.8, w: 2.5, h: 1.0, color: "0EA5E9" },
      { id: "bus", label: "Schema Event Bus", x: 4.3, y: 2.8, w: 2.5, h: 1.0, color: "8B5CF6" },
      { id: "det", label: "Anomaly Detector", x: 7.6, y: 2.0, w: 2.5, h: 0.95, color: "F59E0B" },
      { id: "rem", label: "Safe Remediation", x: 7.6, y: 3.6, w: 2.5, h: 0.95, color: "10B981" },
    ],
    edges: [["src", "bus"], ["bus", "det"], ["bus", "rem"]],
  },
  "rag-pipeline": {
    id: "rag-pipeline",
    name: "Grounded Ontology RAG Pipeline",
    nodes: [
      { id: "q", label: "Operator Intent", x: 0.9, y: 2.8, w: 2.2, h: 1.0, color: "0EA5E9" },
      { id: "ont", label: "Ontology Graph", x: 3.9, y: 2.8, w: 2.4, h: 1.0, color: "2563EB" },
      { id: "ver", label: "Verifier + Policy", x: 7.1, y: 2.8, w: 2.4, h: 1.0, color: "10B981" },
      { id: "ans", label: "Cited Answer", x: 10.2, y: 2.8, w: 2.1, h: 1.0, color: "6366F1" },
    ],
    edges: [["q", "ont"], ["ont", "ver"], ["ver", "ans"]],
  },
});

export function buildArchitecturePresetPrimitives(presetId) {
  const preset = ARCHITECTURE_PRESETS[presetId] ?? ARCHITECTURE_PRESETS.aca;
  const byId = new Map(preset.nodes.map((n) => [n.id, n]));
  const shapes = preset.nodes.map((n) => ({
    kind: "shape",
    name: `Arch Node ${n.label}`,
    geom: "roundRect",
    cornerRadius: 10000,
    x: n.x, y: n.y, w: n.w, h: n.h,
    fill: n.color,
    border: "none",
    text: { runs: [{ text: n.label, bold: true, sizePt: 12, color: "FFFFFF" }], align: "center", valign: "middle" },
  }));
  const connectors = preset.edges
    .map(([fromId, toId], i) => {
      const a = byId.get(fromId);
      const b = byId.get(toId);
      if (!a || !b) return null;
      return {
        kind: "connector",
        name: `Arch Edge ${i + 1}`,
        points: [[a.x + a.w, a.y + a.h / 2], [b.x, b.y + b.h / 2]],
        color: "64748B",
        widthPt: 1.4,
        tailEnd: "triangle",
      };
    })
    .filter(Boolean);
  return [...shapes, ...connectors];
}
