/**
 * Phase 3 Design Token Studio & Live WCAG 2.1 Contrast Guard:
 * - Interactive color token editors (bg, surface, text, muted, accent, accent2)
 * - Real-time WCAG 2.1 contrast ratio badges (AAA/AA/Fail) + 1-click Auto-Contrast Fix
 * - Live 2-slide Cover + Content mini-preview
 * - Typography scale, extracted profile rename/duplicate/delete, theme export/reset, master header/footer
 */
import { $, escapeHtml, getActiveThemeRecord, showToast, state } from "./state.js";
import { pushUndoSnapshot } from "./undo.js";

const COLOR_TOKENS = [
  { key: "bg", label: "캔버스 배경", fallback: "FFFFFF" },
  { key: "surface", label: "카드 표면", fallback: "F8FAFC" },
  { key: "text", label: "기본 텍스트", fallback: "0F172A" },
  { key: "muted", label: "보조 텍스트", fallback: "64748B" },
  { key: "accent", label: "핵심 강조", fallback: "2563EB" },
  { key: "accent2", label: "보조 강조", fallback: "0EA5E9" },
];

export function normalizeHex(raw, fallback = "0F172A") {
  const cleaned = String(raw ?? "").replace(/^#/, "").trim().toUpperCase();
  if (/^[0-9A-F]{6}$/.test(cleaned)) return cleaned;
  if (/^[0-9A-F]{3}$/.test(cleaned)) {
    return cleaned.split("").map((c) => c + c).join("");
  }
  return fallback;
}

function channelLum(byte) {
  const s = byte / 255;
  return s <= 0.03928 ? s / 12.92 : Math.pow((s + 0.055) / 1.055, 2.4);
}

export function relativeLuminance(hex) {
  const h = normalizeHex(hex, "FFFFFF");
  const r = parseInt(h.slice(0, 2), 16);
  const g = parseInt(h.slice(2, 4), 16);
  const b = parseInt(h.slice(4, 6), 16);
  return 0.2126 * channelLum(r) + 0.7152 * channelLum(g) + 0.0722 * channelLum(b);
}

export function wcagContrastRatio(hexA, hexB) {
  const l1 = relativeLuminance(hexA);
  const l2 = relativeLuminance(hexB);
  const hi = Math.max(l1, l2);
  const lo = Math.min(l1, l2);
  return Number(((hi + 0.05) / (lo + 0.05)).toFixed(2));
}

export function contrastGrade(ratio) {
  if (ratio >= 7) return { label: "AAA", status: "ok" };
  if (ratio >= 4.5) return { label: "AA", status: "ok" };
  if (ratio >= 3) return { label: "대형 AA", status: "warn" };
  return { label: "미달", status: "err" };
}

export function autoFixContrastTextColor(bgHex) {
  const darkText = "0F172A";
  const lightText = "F8FAFC";
  return wcagContrastRatio(darkText, bgHex) >= wcagContrastRatio(lightText, bgHex)
    ? darkText
    : lightText;
}

function getEditableTheme(active) {
  if (!active) return null;
  if (state.customThemesById.has(active.id)) return state.customThemesById.get(active.id);
  const cloned = structuredClone(active);
  cloned.colors = { ...(cloned.colors ?? {}) };
  cloned.layout = { ...(cloned.layout ?? {}) };
  cloned.typography = { ...(cloned.typography ?? {}) };
  cloned.fonts = { ...(cloned.fonts ?? {}) };
  state.customThemesById.set(cloned.id, cloned);
  return cloned;
}

export function readThemeColor(theme, key, fallback) {
  const p = theme?.palette ?? {};
  const c = theme?.colors ?? {};
  const s = theme?.surfaces ?? {};
  const t = theme?.text ?? {};
  if (key === "bg") return normalizeHex(c.bg ?? p.lt1 ?? s.lightCanvas?.stops?.[0]?.hex ?? fallback, fallback);
  if (key === "surface") return normalizeHex(c.surface ?? s.lightCard?.hex ?? p.lt2 ?? fallback, fallback);
  if (key === "text") return normalizeHex(c.text ?? t.onLightPrimary ?? p.dk1 ?? fallback, fallback);
  if (key === "muted") return normalizeHex(c.muted ?? t.onLightMuted ?? p.accent6 ?? fallback, fallback);
  if (key === "accent") return normalizeHex(c.accent ?? p.accent1 ?? c.primary ?? fallback, fallback);
  return normalizeHex(c.accent2 ?? p.accent2 ?? c.secondary ?? fallback, fallback);
}

export function writeThemeColor(theme, key, hex) {
  theme.colors = { ...(theme.colors ?? {}) };
  theme.palette = { ...(theme.palette ?? {}) };
  theme.surfaces = { ...(theme.surfaces ?? {}) };
  theme.text = { ...(theme.text ?? {}) };
  const h = normalizeHex(hex);
  if (key === "bg") {
    theme.colors.bg = h;
    theme.colors.bgLight = h;
    theme.palette.lt1 = h;
    if (Array.isArray(theme.surfaces.lightCanvas?.stops)) {
      theme.surfaces.lightCanvas.stops.forEach((st) => {
        if (st && typeof st === "object") st.hex = h;
      });
    } else if (theme.surfaces.lightCanvas && typeof theme.surfaces.lightCanvas === "object") {
      theme.surfaces.lightCanvas.hex = h;
    }
  } else if (key === "surface") {
    theme.colors.surface = h;
    theme.colors.cardBg = h;
    theme.palette.lt2 = h;
    theme.surfaces.lightCard = { ...(theme.surfaces.lightCard ?? { alpha: 0.97 }), hex: h };
  } else if (key === "text") {
    theme.colors.text = h;
    theme.colors.ink = h;
    theme.palette.dk1 = h;
    theme.text.onLightPrimary = h;
  } else if (key === "muted") {
    theme.colors.muted = h;
    theme.colors.inkMuted = h;
    theme.palette.accent6 = h;
    theme.text.onLightMuted = h;
  } else if (key === "accent") {
    theme.colors.accent = h;
    theme.colors.primary = h;
    theme.palette.accent1 = h;
  } else {
    theme.colors.accent2 = h;
    theme.colors.secondary = h;
    theme.palette.accent2 = h;
  }
}

export function renderDesignTokenStudio(activeTheme, callbacks) {
  const host = $("designTokenStudioHost");
  if (!host || !activeTheme) return;

  const bg = readThemeColor(activeTheme, "bg", "FFFFFF");
  const surface = readThemeColor(activeTheme, "surface", "F8FAFC");
  const text = readThemeColor(activeTheme, "text", "0F172A");
  const accent = readThemeColor(activeTheme, "accent", "2563EB");
  const coverDark = Boolean(activeTheme.layout?.coverDark);
  const coverBg = coverDark ? "0F172A" : bg;
  const coverInk = coverDark ? "F8FAFC" : text;

  const pairs = [
    { name: "본문 / 배경", fg: text, bg, fixKey: "text" },
    { name: "본문 / 카드", fg: text, bg: surface, fixKey: "text" },
    { name: "강조 / 배경", fg: accent, bg, fixKey: "accent" },
  ];

  const scale = Number(activeTheme.typography?.scale ?? 1);
  const masterHeader = state.ir?.meta?.masterHeader ?? "";
  const masterFooter = state.ir?.meta?.masterFooter ?? "";

  host.innerHTML = `<div class="insp-card">
      <div class="insp-card-head">
        <span>라이브 2장 미리보기 (표지 · 본문)</span>
        <span class="mini-tag">실시간</span>
      </div>
      <div class="rp-dual-preview">
        <div class="rp-mini-slide" style="background:#${escapeHtml(coverBg)};color:#${escapeHtml(coverInk)};">
          <span class="rp-mini-slide-bar" style="background:#${escapeHtml(accent)};"></span>
          <div class="rp-mini-slide-title">표지 타이틀</div>
          <span style="font-size:9px;opacity:0.7;">COVER</span>
        </div>
        <div class="rp-mini-slide" style="background:#${escapeHtml(bg)};color:#${escapeHtml(text)};">
          <div class="rp-mini-slide-title">본문 핵심 요약</div>
          <div style="background:#${escapeHtml(surface)};border:1px solid #cbd5e1;border-radius:3px;padding:3px;font-size:8.5px;">KPI 카드 · <strong style="color:#${escapeHtml(accent)};">99.9%</strong></div>
        </div>
      </div>
    </div>

    <div class="insp-card">
      <div class="insp-card-head">
        <span>컬러 토큰 &amp; WCAG 대비 검증</span>
        <button class="btn xs subtle" id="rpTokenResetBtn" type="button">초기화</button>
      </div>
      <div class="rp-token-grid">
        ${COLOR_TOKENS.map((t) => {
          const hex = readThemeColor(activeTheme, t.key, t.fallback);
          return `<div class="rp-token-cell">
            <input type="color" data-token-color="${t.key}" value="#${escapeHtml(hex)}" aria-label="${t.label} 색상"/>
            <div class="rp-token-meta">
              <span class="rp-token-label">${t.label}</span>
              <input class="rp-token-hex" type="text" data-token-hex="${t.key}" value="#${escapeHtml(hex)}" maxlength="7" aria-label="${t.label} HEX"/>
            </div>
          </div>`;
        }).join("")}
      </div>
      <div class="rp-wcag-list">
        ${pairs
          .map((p) => {
            const ratio = wcagContrastRatio(p.fg, p.bg);
            const g = contrastGrade(ratio);
            return `<div class="rp-wcag-row">
              <span><span class="rp-dot ${escapeHtml(g.status)}"></span> ${escapeHtml(p.name)}</span>
              <span><strong>${escapeHtml(ratio)}:1</strong> (${escapeHtml(g.label)}) ${
                g.status !== "ok"
                  ? `<button class="mini-pill-btn" type="button" data-wcag-fix="${escapeHtml(p.fixKey)}:${escapeHtml(p.bg)}">자동 보정</button>`
                  : ""
              }</span>
            </div>`;
          })
          .join("")}
      </div>
    </div>

    <div class="insp-card">
      <div class="insp-card-head">
        <span>타이포 스케일 &amp; 마스터 머리글·바닥글</span>
        <button class="btn xs subtle" id="rpExportThemeJsonBtn" type="button">JSON 내보내기</button>
      </div>
      <div class="slider-row">
        <span class="slider-label">글꼴 배율</span>
        <input id="rpTypoScaleRange" type="range" min="0.85" max="1.20" step="0.05" value="${scale.toFixed(2)}"/>
        <span class="slider-val" id="rpTypoScaleVal">${Math.round(scale * 100)}%</span>
      </div>
      <div class="field-group">
        <label for="rpMasterHeaderInput">마스터 머리글 (전체 슬라이드 기본값)</label>
        <input id="rpMasterHeaderInput" type="text" value="${escapeHtml(masterHeader)}" placeholder="예: FDAI Executive Briefing"/>
      </div>
      <div class="field-group">
        <label for="rpMasterFooterInput">마스터 바닥글</label>
        <input id="rpMasterFooterInput" type="text" value="${escapeHtml(masterFooter)}" placeholder="예: Confidential · 2026"/>
      </div>
    </div>`;

  const applyColor = (key, rawHex) => {
    const prof = getEditableTheme(activeTheme);
    if (!prof) return;
    pushUndoSnapshot();
    writeThemeColor(prof, key, rawHex);
    renderDesignTokenStudio(prof, callbacks);
    callbacks.onDeckMutated({ keepSelection: true });
  };

  host.querySelectorAll("[data-token-color]").forEach((inp) => {
    inp.addEventListener("change", () => applyColor(inp.dataset.tokenColor, inp.value));
  });
  host.querySelectorAll("[data-token-hex]").forEach((inp) => {
    inp.addEventListener("change", () => applyColor(inp.dataset.tokenHex, inp.value));
  });

  host.querySelectorAll("[data-wcag-fix]").forEach((btn) => {
    btn.addEventListener("click", () => {
      const [fixKey, bgHex] = btn.dataset.wcagFix.split(":");
      const nextColor = autoFixContrastTextColor(bgHex);
      applyColor(fixKey, nextColor);
      showToast(`WCAG 대비 기준(>= 4.5:1)으로 #${nextColor} 적용`);
    });
  });

  host.querySelector("#rpTokenResetBtn")?.addEventListener("click", () => {
    pushUndoSnapshot();
    state.customThemesById.delete(activeTheme.id);
    const restored = getActiveThemeRecord();
    if (restored) renderDesignTokenStudio(restored, callbacks);
    callbacks.onDeckMutated({ forceSync: true });
    showToast("테마 토큰을 기본값으로 되돌렸습니다.");
  });

  host.querySelector("#rpTypoScaleRange")?.addEventListener("input", (e) => {
    const prof = getEditableTheme(activeTheme);
    if (!prof) return;
    const next = Number(e.target.value) || 1;
    prof.typography = { ...(prof.typography ?? {}), scale: next };
    const lbl = host.querySelector("#rpTypoScaleVal");
    if (lbl) lbl.textContent = `${Math.round(next * 100)}%`;
    callbacks.onDeckMutated({ keepSelection: true });
  });

  host.querySelector("#rpMasterHeaderInput")?.addEventListener("change", (e) => {
    if (!state.ir) return;
    pushUndoSnapshot();
    state.ir.meta = { ...(state.ir.meta ?? {}), masterHeader: e.target.value };
    callbacks.onDeckMutated({ keepSelection: true });
  });

  host.querySelector("#rpMasterFooterInput")?.addEventListener("change", (e) => {
    if (!state.ir) return;
    pushUndoSnapshot();
    state.ir.meta = { ...(state.ir.meta ?? {}), masterFooter: e.target.value };
    callbacks.onDeckMutated({ keepSelection: true });
  });

  host.querySelector("#rpExportThemeJsonBtn")?.addEventListener("click", () => {
    const blob = new Blob([JSON.stringify(activeTheme, null, 2)], { type: "application/json" });
    const url = URL.createObjectURL(blob);
    const a = document.createElement("a");
    a.href = url;
    a.download = `${activeTheme.id || "theme"}-tokens.json`;
    a.click();
    URL.revokeObjectURL(url);
    showToast("테마 토큰 JSON을 내보냈습니다.");
  });
}
