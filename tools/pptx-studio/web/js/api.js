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
};
