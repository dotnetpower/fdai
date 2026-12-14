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

  streamCopilotChat: async (payload, { signal, onStatus, onDelta } = {}) => {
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

    while (true) {
      const { value, done } = await reader.read();
      if (done) break;
      buffer += decoder.decode(value, { stream: true });
      const blocks = buffer.split("\n\n");
      buffer = blocks.pop() ?? "";
      for (const block of blocks) {
        let evName = "message";
        let dataStr = "";
        for (const line of block.split("\n")) {
          if (line.startsWith("event:")) evName = line.slice(6).trim();
          else if (line.startsWith("data:")) dataStr += line.slice(5).trim();
        }
        if (!dataStr) continue;
        let parsed = null;
        try {
          parsed = JSON.parse(dataStr);
        } catch {
          continue;
        }
        if (evName === "status") onStatus?.(parsed.message ?? "");
        else if (evName === "delta") onDelta?.(parsed.delta ?? "");
        else if (evName === "done") finalMessage = parsed.message ?? null;
        else if (evName === "error") throw new Error(parsed.error ?? "Copilot 오류가 발생했습니다.");
      }
    }
    return finalMessage;
  },
};
