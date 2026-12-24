/** Design Tab: Built-in Style Packs, Reference PPTX/POTX/THMX Import, Cover Bg Pin, DNA Micro-Tweaks. */
import { extractDesignPacketFromFile } from "../pptx-browser-reader.js";
import { renderDesignTokenStudio } from "./design-tokens-editor.js";

let latestDesignCallbacks = null;
import { api } from "./api.js";
import {
  $,
  escapeHtml,
  getActiveThemeRecord,
  getCoverBgCandidates,
  showToast,
  state,
} from "./state.js";
import { pushUndoSnapshot } from "./undo.js";

function extractSwatches(theme) {
  if (!theme) return [];
  if (Array.isArray(theme.swatches) && theme.swatches.length > 0) {
    return theme.swatches.filter(Boolean);
  }
  const p = theme.palette ?? {};
  return [p.lt1, p.dk1, p.accent1, p.accent2, p.accent3].filter(Boolean);
}

function renderSwatches(theme) {
  return extractSwatches(theme)
    .slice(0, 5)
    .map((hex) => `<span class="swatch" style="background:#${escapeHtml(hex)}" title="#${escapeHtml(hex)}"></span>`)
    .join("");
}

function renderPresetCard(t, activeId) {
  const sw = extractSwatches(t);
  const dark = Boolean(t.layout?.coverDark);
  const canvasHex = dark ? (sw[1] ?? "0F172A") : (sw[0] ?? "F8FAFC");
  const inkHex = dark ? "F8FAFC" : "0F172A";
  const accentHex = sw[2] ?? "0F62FE";
  const accent2Hex = sw[3] ?? accentHex;
  const active = t.id === activeId;
  return `<div class="preset-card${active ? " active" : ""}" data-theme-id="${escapeHtml(t.id)}" title="${escapeHtml(t.description || t.name)}">
    <div class="preset-specimen" style="background:#${escapeHtml(canvasHex)};color:#${inkHex};">
      <div class="preset-specimen-aa">Aa 가</div>
      <div class="preset-specimen-bars">
        <span style="background:#${escapeHtml(accentHex)}"></span>
        <span style="background:#${escapeHtml(accent2Hex)};opacity:0.75"></span>
      </div>
      ${active ? `<span class="preset-active-dot" aria-label="활성 테마">✓</span>` : ""}
    </div>
    <div class="preset-card-foot">
      <span class="preset-name">${escapeHtml(t.name)}</span>
      <div class="swatch-row compact">${renderSwatches(t)}</div>
    </div>
  </div>`;
}

function renderExtractedCard(t, activeId) {
  const active = t.id === activeId;
  const hasBg = Boolean(t.sourceMeta?.coverBackgroundInfo || state.customThemesById.get(t.id)?.surfaces?.coverBackgroundImage?.dataUrl);
  const slidesCnt = t.sourceMeta?.totalSlides ? `${t.sourceMeta.totalSlides}장` : "프로파일";
  return `<div class="style-card${active ? " active" : ""}" data-theme-id="${escapeHtml(t.id)}">
    <div class="section-head">
      <span class="style-name">${escapeHtml(t.name)}</span>
      <span class="count-chip">${escapeHtml(slidesCnt)}</span>
    </div>
    <div class="extracted-meta-row">
      <div class="swatch-row compact">${renderSwatches(t)}</div>
      ${hasBg ? `<span class="mini-tag">표지 배경 포함</span>` : ""}
    </div>
  </div>`;
}

export function renderDesignPanel(callbacks) {
  latestDesignCallbacks = callbacks;
  const activeId = state.ir?.theme ?? "copilot-luminous";
  const builtIn = state.themes.filter((t) => !t.extracted && !t.sourceMeta?.extracted);
  const custom = state.themes.filter((t) => Boolean(t.extracted || t.sourceMeta?.extracted));

  const styleList = $("styleList");
  if (styleList) {
    styleList.innerHTML = builtIn.map((t) => renderPresetCard(t, activeId)).join("");
    styleList.querySelectorAll(".preset-card").forEach((card) => {
      card.addEventListener("click", () => applyThemeSelection(card.dataset.themeId, callbacks));
    });
  }

  const cachedList = $("cachedStyleList");
  if ($("cachedCountChip")) $("cachedCountChip").textContent = String(custom.length);
  if (cachedList) {
    cachedList.innerHTML =
      custom.length === 0
        ? `<p class="hint">저장된 추출 프로파일이 없습니다.</p>`
        : custom.map((t) => renderExtractedCard(t, activeId)).join("");
    cachedList.querySelectorAll(".style-card").forEach((card) => {
      card.addEventListener("click", () => applyThemeSelection(card.dataset.themeId, callbacks));
    });
  }

  syncDnaControls();
}

export function syncDnaControls() {
  const active = getActiveThemeRecord();
  if (active && latestDesignCallbacks) {
    renderDesignTokenStudio(active, latestDesignCallbacks);
  }
  if ($("dnaThemeTitle")) $("dnaThemeTitle").textContent = active?.name ?? "활성 테마";
  if ($("dnaVersionChip")) $("dnaVersionChip").textContent = active?.profileVersion ? `v${active.profileVersion}` : "Preset";
  if ($("dnaSwatches")) $("dnaSwatches").innerHTML = renderSwatches(active);

  const heroSpecimen = $("dnaHeroSpecimen");
  if (heroSpecimen && active) {
    const sw = extractSwatches(active);
    const dark = Boolean(active.layout?.coverDark);
    const bgHex = dark ? (sw[1] ?? "0F172A") : (sw[0] ?? "F8FAFC");
    const fgHex = dark ? "F8FAFC" : "0F172A";
    const accentHex = sw[2] ?? "0F62FE";
    heroSpecimen.style.background = `#${bgHex}`;
    heroSpecimen.style.color = `#${fgHex}`;
    const fontLabel = active.fonts?.sansBody || "Pretendard";
    heroSpecimen.innerHTML = `<span class="hero-aa">Aa 가</span>
      <span class="hero-font-pill" style="background:#${escapeHtml(accentHex)};color:#ffffff;">${escapeHtml(fontLabel)}</span>`;
  }

  const layout = active?.layout ?? {};
  const typo = active?.typography ?? {};
  if ($("tweakCoverDark")) $("tweakCoverDark").checked = Boolean(layout.coverDark);
  if ($("tweakUseCoverBg")) $("tweakUseCoverBg").checked = Boolean(active?.surfaces?.coverBackgroundImage?.dataUrl || state.pinnedCoverBgThemeId);
  if ($("tweakContentDark")) $("tweakContentDark").checked = Boolean(layout.contentDark);
  if ($("tweakCardShadow")) $("tweakCardShadow").checked = layout.cardShadowEnabled !== false;
  if ($("tweakSerifPairing")) $("tweakSerifPairing").checked = typo.serifPairing !== false;
  if ($("tweakKoFont") && active?.fonts?.sansBody) $("tweakKoFont").value = active.fonts.sansBody;

  const bgSel = $("dnaCoverBgSource");
  if (bgSel) {
    const candidates = getCoverBgCandidates();
    bgSel.innerHTML =
      `<option value="">활성 테마 기본값</option>` +
      candidates
        .map(
          (prof) =>
            `<option value="${escapeHtml(prof.id)}" ${prof.id === state.pinnedCoverBgThemeId ? "selected" : ""}>${escapeHtml(prof.name)} (표지 배경 유지)</option>`,
        )
        .join("");
  }
}

function applyThemeSelection(themeId, callbacks) {
  if (!state.ir || state.ir.theme === themeId) return;
  pushUndoSnapshot();
  state.ir.theme = themeId;
  api.saveSettings({ activeThemeId: themeId });
  renderDesignPanel(callbacks);
  callbacks.onDeckMutated();
  showToast(`테마 적용: ${themeId}`);
}

function ensureEditableCustomTheme() {
  const active = getActiveThemeRecord();
  if (!active) return null;
  if (state.customThemesById.has(active.id)) return state.customThemesById.get(active.id);
  const cloned = structuredClone(active);
  cloned.layout = { ...(cloned.layout ?? {}) };
  cloned.typography = { ...(cloned.typography ?? {}) };
  cloned.fonts = { ...(cloned.fonts ?? {}) };
  state.customThemesById.set(cloned.id, cloned);
  return cloned;
}

async function handleStyleFileImport(file, callbacks) {
  if (!file) return;
  const status = $("importStatus");
  if (status) status.textContent = `"${file.name}" 분석 중...`;
  try {
    let data;
    if (typeof DecompressionStream === "function") {
      const packet = await extractDesignPacketFromFile(file, { coverSlideNumber: 1 });
      data = await api.importStylePacket(packet);
    } else {
      data = await api.importStyleBinary(file);
    }
    state.customThemesById.set(data.stylePack.id, data.stylePack);
    state.themes = data.themes;
    if (data.stylePack.surfaces?.coverBackgroundImage?.dataUrl) {
      state.pinnedCoverBgThemeId = data.stylePack.id;
    }
    state.ir.theme = data.stylePack.id;
    if (status) status.textContent = `"${data.stylePack.name}" 추출 및 적용 완료`;
    renderDesignPanel(callbacks);
    callbacks.onDeckMutated();
    showToast(`디자인 프로파일 적용: ${data.stylePack.name}`);
  } catch (err) {
    if (status) status.textContent = `오류: ${err.message}`;
    showToast(`스타일 추출 실패: ${err.message}`);
  }
}

function renderRefDeckList(callbacks) {
  const box = $("refDeckList");
  if (!box) return;
  if (!state.scannedDecks.length) {
    box.innerHTML = "";
    return;
  }
  box.innerHTML = state.scannedDecks
    .slice(0, 12)
    .map(
      (item, idx) => `<div class="ref-item" data-ref-idx="${idx}">
        <div class="section-head">
          <span class="style-name">${escapeHtml(item.fileName)}</span>
          <span class="count-chip">${escapeHtml(item.status === "ready" ? `${item.slideCount ?? "?"}장` : item.status)}</span>
        </div>
        <div class="swatch-row">${(item.swatches ?? []).map((h) => `<span class="swatch" style="background:#${escapeHtml(h)}"></span>`).join("")}</div>
      </div>`,
    )
    .join("");

  box.querySelectorAll(".ref-item").forEach((el) => {
    el.addEventListener("click", async () => {
      const item = state.scannedDecks[Number(el.dataset.refIdx)];
      if (!item) return;
      showToast(`"${item.fileName}" 스타일 추출 중...`);
      try {
        const res = await api.extractReferenceDeck({
          filePath: item.filePath,
          allowComFallback: state.comBridgeAvailable,
        });
        state.customThemesById.set(res.stylePack.id, res.stylePack);
        state.themes = res.themes;
        if (res.stylePack.surfaces?.coverBackgroundImage?.dataUrl) {
          state.pinnedCoverBgThemeId = res.stylePack.id;
        }
        state.ir.theme = res.stylePack.id;
        renderDesignPanel(callbacks);
        callbacks.onDeckMutated();
        showToast(`"${res.stylePack.name}" 적용 완료`);
      } catch (err) {
        showToast(`추출 실패: ${err.message}`);
      }
    });
  });
}

export function wireDesignPanelEvents(callbacks) {
  $("pptxImportBtn")?.addEventListener("click", () => $("pptxImportInput")?.click());
  $("pptxImportInput")?.addEventListener("change", (e) => {
    const file = e.target.files?.[0];
    e.target.value = "";
    handleStyleFileImport(file, callbacks);
  });

  const dz = $("importDropZone");
  dz?.addEventListener("dragover", (e) => {
    e.preventDefault();
    dz.classList.add("drag-over");
  });
  dz?.addEventListener("dragleave", () => dz.classList.remove("drag-over"));
  dz?.addEventListener("drop", (e) => {
    e.preventDefault();
    dz.classList.remove("drag-over");
    const file = e.dataTransfer?.files?.[0];
    if (file) handleStyleFileImport(file, callbacks);
  });

  $("scanFolderBtn")?.addEventListener("click", async () => {
    const dirPath = $("refDirInput")?.value.trim();
    if (!dirPath) return;
    try {
      const res = await api.scanReferenceFolder(dirPath);
      state.scannedDecks = res.scan?.items ?? [];
      renderRefDeckList(callbacks);
      showToast(`${state.scannedDecks.length}개 예시 파일 발견`);
    } catch (err) {
      showToast(`폴더 스캔 실패: ${err.message}`);
    }
  });

  $("dnaCoverBgSource")?.addEventListener("change", (e) => {
    state.pinnedCoverBgThemeId = e.target.value;
    api.saveSettings({ pinnedCoverBgThemeId: state.pinnedCoverBgThemeId });
    callbacks.onDeckMutated();
  });

  const bindTweak = (id, fn) => {
    $(id)?.addEventListener("change", (e) => {
      const prof = ensureEditableCustomTheme();
      if (!prof) return;
      fn(prof, e.target);
      callbacks.onDeckMutated();
    });
  };

  bindTweak("tweakCoverDark", (p, el) => {
    p.layout = { ...(p.layout ?? {}), coverDark: el.checked };
  });
  bindTweak("tweakUseCoverBg", (p, el) => {
    p.surfaces = { ...(p.surfaces ?? {}) };
    if (!el.checked) {
      if (p.surfaces.coverBackgroundImage) {
        p._savedCoverBg = p.surfaces.coverBackgroundImage;
        delete p.surfaces.coverBackgroundImage;
      }
      state.pinnedCoverBgThemeId = "";
      api.saveSettings({ pinnedCoverBgThemeId: "" });
    } else if (p._savedCoverBg) {
      p.surfaces.coverBackgroundImage = p._savedCoverBg;
    }
  });
  bindTweak("tweakContentDark", (p, el) => {
    p.layout = { ...(p.layout ?? {}), contentDark: el.checked };
  });
  bindTweak("tweakCardShadow", (p, el) => {
    p.layout = { ...(p.layout ?? {}), cardShadowEnabled: el.checked };
  });
  bindTweak("tweakSerifPairing", (p, el) => {
    p.typography = { ...(p.typography ?? {}), serifPairing: el.checked };
  });
  bindTweak("tweakKoFont", (p, el) => {
    p.fonts = { ...(p.fonts ?? {}), sansDisplay: el.value, sansBody: el.value };
  });
}
