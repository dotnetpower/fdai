/** API client wrappers for @fdai/pptx-studio local HTTP server. */

async function jsonRequest(url, options = {}) {
  const resp = await fetch(url, options);
  const data = await resp.json().catch(() => ({ ok: false, error: resp.statusText }));
  if (!resp.ok || data.ok === false) {
    const err = new Error(data.error ?? `HTTP ${resp.status}`);
    err.status = resp.status;
    err.code = data.code;
    throw err;
  }
  return data;
}

export const api = {
  bootstrap: () => jsonRequest("/api/bootstrap"),

  listDecks: () => jsonRequest("/api/decks"),

  getDeckCoverPreview: (id) => jsonRequest(`/api/decks/${encodeURIComponent(id)}/cover-preview`),

  getDeck: (id) => jsonRequest(`/api/decks/${encodeURIComponent(id)}`),

  createDeck: (payload) =>
    jsonRequest("/api/decks", {
      method: "POST",
      headers: { "Content-Type": "application/json" },
      body: JSON.stringify(payload),
    }),

  saveDeck: (id, payload) =>
    jsonRequest(`/api/decks/${encodeURIComponent(id)}`, {
      method: "PUT",
      headers: { "Content-Type": "application/json" },
      body: JSON.stringify(payload),
    }),

  renameDeck: (id, title) =>
    jsonRequest(`/api/decks/${encodeURIComponent(id)}`, {
      method: "PATCH",
      headers: { "Content-Type": "application/json" },
      body: JSON.stringify({ title }),
    }),

  duplicateDeck: (id, title) =>
    jsonRequest(`/api/decks/${encodeURIComponent(id)}/duplicate`, {
      method: "POST",
      headers: { "Content-Type": "application/json" },
      body: JSON.stringify({ title }),
    }),

  deleteDeck: (id) =>
    jsonRequest(`/api/decks/${encodeURIComponent(id)}`, { method: "DELETE" }),

  importDeckPptx: (file) =>
    jsonRequest("/api/decks/import-pptx", {
      method: "POST",
      headers: {
        "Content-Type": "application/octet-stream",
        "X-Deck-Name": encodeURIComponent(file.name),
      },
      body: file,
    }),

  preview: (payload) =>
    jsonRequest("/api/preview", {
      method: "POST",
      headers: { "Content-Type": "application/json" },
      body: JSON.stringify(payload),
    }),

  saveSettings: (patch) =>
    jsonRequest("/api/settings", {
      method: "POST",
      headers: { "Content-Type": "application/json" },
      body: JSON.stringify(patch),
    }).catch(() => {}),

  importStylePacket: (packet) =>
    jsonRequest("/api/import-style-packet", {
      method: "POST",
      headers: { "Content-Type": "application/json" },
      body: JSON.stringify(packet),
    }),

  importStyleBinary: (file) =>
    jsonRequest("/api/import-style", {
      method: "POST",
      headers: {
        "Content-Type": "application/octet-stream",
        "X-Style-Name": encodeURIComponent(file.name),
      },
      body: file,
    }),

  scanReferenceFolder: (dirPath) =>
    jsonRequest("/api/reference-decks/scan", {
      method: "POST",
      headers: { "Content-Type": "application/json" },
      body: JSON.stringify({ dirPath }),
    }),

  extractReferenceDeck: (payload) =>
    jsonRequest("/api/reference-decks/extract", {
      method: "POST",
      headers: { "Content-Type": "application/json" },
      body: JSON.stringify(payload),
    }),

  refreshCaptures: (payload) =>
    jsonRequest("/api/captures/refresh", {
      method: "POST",
      headers: { "Content-Type": "application/json" },
      body: JSON.stringify(payload),
    }),

  exportPptx: async (payload) => {
    const resp = await fetch("/api/export", {
      method: "POST",
      headers: { "Content-Type": "application/json" },
      body: JSON.stringify(payload),
    });
    if (!resp.ok) {
      const errJson = await resp.json().catch(() => ({ error: resp.statusText }));
      throw new Error(errJson.error ?? resp.statusText);
    }
    return await resp.blob();
  },

  renderChart: (payload) =>
    jsonRequest("/api/charts/render", {
      method: "POST",
      headers: { "Content-Type": "application/json" },
      body: JSON.stringify(payload),
    }),

  sanitizeSvg: (svg) =>
    jsonRequest("/api/svg/sanitize", {
      method: "POST",
      headers: { "Content-Type": "application/json" },
      body: JSON.stringify({ svg }),
    }),

  captureUrl: (payload) =>
    jsonRequest("/api/captures/url", {
      method: "POST",
      headers: { "Content-Type": "application/json" },
      body: JSON.stringify(payload),
    }),

  copilotStatus: () => jsonRequest("/api/copilot/status"),

  loadCopilotChat: (deckId) => jsonRequest(`/api/copilot/chat/${encodeURIComponent(deckId)}`),

  clearCopilotChat: (deckId) =>
    jsonRequest(`/api/copilot/chat/${encodeURIComponent(deckId)}`, { method: "DELETE" }),

  recommendLayout: (payload) =>
    jsonRequest("/api/copilot/recommend-layout", {
      method: "POST",
      headers: { "Content-Type": "application/json" },
      body: JSON.stringify(payload),
    }),

  generateElement: (payload, { signal } = {}) =>
    jsonRequest("/api/copilot/generate-element", {
      method: "POST",
      headers: { "Content-Type": "application/json" },
      body: JSON.stringify(payload),
      signal,
    }),

  streamCopilotChat: async (payload, { signal, onStatus, onDelta, onPhase, onMeta } = {}) => {
    const resp = await fetch("/api/copilot/chat", {
      method: "POST",
      headers: { "Content-Type": "application/json" },
      body: JSON.stringify(payload),
      signal,
    });
    if (!resp.ok) {
      const err = await resp.json().catch(() => ({ error: resp.statusText }));
      throw new Error(err.error ?? `HTTP ${resp.status}`);
    }
    const reader = resp.body.getReader();
    const decoder = new TextDecoder();
    let buffer = "";
    let finalMessage = null;

    const processBlock = (block) => {
      if (!block || !block.trim()) return;
      let evName = "message";
      const dataLines = [];
      for (const rawLine of block.split(/\r?\n/)) {
        const line = rawLine.trimEnd();
        if (!line || line.startsWith(":")) continue;
        if (line.startsWith("event:")) evName = line.slice(6).trim();
        else if (line.startsWith("data:")) dataLines.push(line.slice(5).trimStart());
      }
      if (dataLines.length === 0) return;
      let parsed = null;
      try {
        parsed = JSON.parse(dataLines.join("\n"));
      } catch {
        return;
      }
      if (evName === "status") onStatus?.(parsed.message ?? "");
      else if (evName === "meta") onMeta?.(parsed);
      else if (evName === "phase") onPhase?.(parsed);
      else if (evName === "delta") onDelta?.(parsed.delta ?? "");
      else if (evName === "done") finalMessage = parsed.message ?? null;
      else if (evName === "error") throw new Error(parsed.error ?? "Copilot 오류가 발생했습니다.");
    };

    while (true) {
      const { value, done } = await reader.read();
      if (done) break;
      buffer += decoder.decode(value, { stream: true });
      const blocks = buffer.split(/\r?\n\r?\n/);
      buffer = blocks.pop() ?? "";
      for (const block of blocks) {
        processBlock(block);
      }
    }
    if (buffer.trim()) {
      processBlock(buffer);
    }
    return finalMessage;
  },
};
