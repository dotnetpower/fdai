/** Frontend controller for FDAI PPTX Studio SPA. */
import { extractDesignPacketFromFile } from "./pptx-browser-reader.js";

const state = {
  ir: null,
  facts: null,
  policy: null,
  policyPromptBlock: "",
  themes: [],
  customThemesById: new Map(),
  pinnedCoverBgThemeId: "",
  consoleBaseUrl: "http://127.0.0.1:5290",
  cachedCaptures: {},
  scannedDecks: [],
  lastScanInfo: null,
  lastBrowserPacket: null,
  comBridgeAvailable: false,
  activeSlideIndex: 0,
  viewMode: "single",
  lastPreviewHtml: "",
  lastFactReport: null,
  lastCopyReport: null,
};

let previewTimer = null;

const $ = (id) => document.getElementById(id);

function showToast(msg) {
  const el = $("toast");
  el.textContent = msg;
  el.classList.add("show");
  clearTimeout(el._t);
  el._t = setTimeout(() => el.classList.remove("show"), 2800);
}

function escapeHtml(str) {
  return String(str ?? "")
    .replaceAll("&", "&amp;")
    .replaceAll("<", "&lt;")
    .replaceAll(">", "&gt;")
    .replaceAll('"', "&quot;");
}

function getActiveThemeRecord() {
  const activeId = state.ir?.theme ?? "copilot-luminous";
  return state.customThemesById.get(activeId) ?? state.themes.find((t) => t.id === activeId) ?? null;
}

function getCoverBgCandidates() {
  return [...state.customThemesById.values()].filter(
    (prof) => Boolean(prof?.surfaces?.coverBackgroundImage?.dataUrl),
  );
}

function buildRequestIr() {
  if (!state.ir) return null;
  const activeTheme = getActiveThemeRecord();
  const activeHasOwnBg = Boolean(activeTheme?.surfaces?.coverBackgroundImage?.dataUrl);
  const activeHasOwnClosingBg = Boolean(activeTheme?.surfaces?.closingBackgroundImage?.dataUrl);
  const pinnedProf = state.pinnedCoverBgThemeId
    ? state.customThemesById.get(state.pinnedCoverBgThemeId) ?? null
    : null;
  const pinnedBg = pinnedProf?.surfaces?.coverBackgroundImage ?? null;
  const pinnedClosingBg = pinnedProf?.surfaces?.closingBackgroundImage ?? null;

  const needPinnedCover =
    Boolean(pinnedBg?.dataUrl) && !(activeHasOwnBg && pinnedProf.id === activeTheme.id);
  const needPinnedClosing =
    Boolean(pinnedClosingBg?.dataUrl) && !(activeHasOwnClosingBg && pinnedProf.id === activeTheme.id);

  if (!needPinnedCover && !needPinnedClosing) {
    return state.ir;
  }

  const clonedSlides = (state.ir.slides ?? []).map((slide, idx) => {
    if (
      needPinnedCover &&
      idx === 0 &&
      slide.archetype === "cover" &&
      !slide.backgroundImage?.dataUrl &&
      !slide.backgroundImage?.path
    ) {
      return {
        ...slide,
        backgroundImage: {
          dataUrl: pinnedBg.dataUrl,
          ext: pinnedBg.ext ?? "jpeg",
          coverDark: Boolean(pinnedProf.layout?.coverDark),
          coverTextZone: pinnedProf.layout?.coverTextZone ?? null,
        },
      };
    }
    if (
      needPinnedClosing &&
      slide.archetype === "closing" &&
      !slide.backgroundImage?.dataUrl &&
      !slide.backgroundImage?.path
    ) {
      return {
        ...slide,
        backgroundImage: {
          dataUrl: pinnedClosingBg.dataUrl,
          ext: pinnedClosingBg.ext ?? "jpeg",
          closingDark: Boolean(pinnedProf.layout?.closingDark ?? pinnedClosingBg.closingDark),
        },
      };
    }
    return slide;
  });
  return { ...state.ir, slides: clonedSlides };
}

function persistUserSettings(patch) {
  fetch("/api/settings", {
    method: "POST",
    headers: { "Content-Type": "application/json" },
    body: JSON.stringify(patch),
  }).catch(() => {});
}

function titleRunsToMarkup(title) {
  if (typeof title === "string") return title;
  if (!Array.isArray(title)) return "";
  return title
    .map((seg) => {
      if (typeof seg === "string") return seg;
      const t = seg.text ?? "";
      return seg.serif || seg.accent ? `*${t}*` : t;
    })
    .join("");
}

function markupToTitleRuns(markup) {
  const runs = [];
  const parts = String(markup ?? "").split(/(\*[^*]+\*)/g);
  for (const part of parts) {
    if (!part) continue;
    if (part.startsWith("*") && part.endsWith("*") && part.length > 2) {
      runs.push({ text: part.slice(1, -1), serif: true, accent: true });
    } else {
      runs.push({ text: part });
    }
  }
  return runs.length > 0 ? runs : [{ text: "" }];
}

function plainTitle(title) {
  return titleRunsToMarkup(title).replaceAll("*", "").replaceAll("\n", " ").trim();
}

function renderSlideList() {
  const list = $("slideList");
  const slides = state.ir?.slides ?? [];
  $("slideCountChip").textContent = String(slides.length);
  list.innerHTML = "";

  slides.forEach((slide, idx) => {
    const btn = document.createElement("button");
    btn.type = "button";
    btn.className = `slide-item${idx === state.activeSlideIndex ? " active" : ""}`;
    btn.dataset.slideIndex = String(idx);
    btn.innerHTML = `
      <div class="slide-item-top">
        <span>#${idx + 1} ${slide.archetype}</span>
        <span>${slide.transition ?? "fade"}</span>
      </div>
      <div class="slide-item-title">${plainTitle(slide.title) || slide.id}</div>
    `;
    btn.addEventListener("click", () => {
      state.activeSlideIndex = idx;
      syncEditorToActiveSlide();
      renderSlideList();
      updateIframeSlideView();
    });
    list.appendChild(btn);
  });
}

function renderStyleList() {
  const list = $("styleList");
  const cachedList = $("cachedStyleList");
  const activeId = state.ir?.theme ?? "copilot-luminous";
  list.innerHTML = "";
  cachedList.innerHTML = "";

  const builtinThemes = state.themes.filter((t) => !t.extracted);
  const extractedThemes = state.themes.filter((t) => t.extracted);
  $("cachedCountChip").textContent = String(extractedThemes.length);

  const buildCard = (theme) => {
    const card = document.createElement("button");
    card.type = "button";
    card.className = `style-card${theme.id === activeId ? " active" : ""}`;
    card.dataset.themeId = theme.id;

    const swatchesHtml = (theme.swatches ?? [])
      .map((hex) => `<span class="swatch" style="background:#${String(hex).replace(/^#/, "")}"></span>`)
      .join("");
    const hasOwnCoverBg = Boolean(theme.sourceMeta?.coverBackgroundInfo);
    const badge = theme.extracted
      ? `${theme.layout?.contentDark ? "PPTX Dark" : "PPTX Light"}${hasOwnCoverBg ? " · 표지배경" : ""}`
      : (theme.layout?.coverDark ? "Dark Keynote" : "Editorial Light");

    card.innerHTML = `
      <div class="style-card-head">
        <span class="style-name">${escapeHtml(theme.name)}</span>
        <span class="style-tag">${escapeHtml(badge)}</span>
      </div>
      <div class="style-desc">${escapeHtml(theme.description || "")}</div>
      <div class="swatches">${swatchesHtml}</div>
    `;
    card.addEventListener("click", () => {
      const clickedProf = state.customThemesById.get(theme.id);
      const clickedHasBg = Boolean(clickedProf?.surfaces?.coverBackgroundImage?.dataUrl);
      if (clickedHasBg) {
        state.pinnedCoverBgThemeId = theme.id;
      }
      state.ir.theme = theme.id;
      $("irJsonEditor").value = JSON.stringify(state.ir, null, 2);
      renderStyleList();
      renderRefDeckList();
      renderDesignDnaInspector();
      requestPreview();
      persistUserSettings({
        activeThemeId: theme.id,
        pinnedCoverBgThemeId: state.pinnedCoverBgThemeId,
      });
      const keptBg = !clickedHasBg && Boolean(state.pinnedCoverBgThemeId);
      showToast(keptBg ? `디자인 적용: ${theme.name} (표지 배경 유지)` : `디자인 적용: ${theme.name}`);
    });
    return card;
  };

  for (const theme of builtinThemes) list.appendChild(buildCard(theme));
  if (extractedThemes.length === 0) {
    cachedList.innerHTML = `<p class="hint">아직 추출된 예시 PPTX 프로파일이 없습니다.</p>`;
  } else {
    for (const theme of extractedThemes) cachedList.appendChild(buildCard(theme));
  }

  const activeTheme = state.themes.find((t) => t.id === activeId);
  $("activeStyleBadge").textContent = `Style: ${activeTheme?.name ?? activeId}`;
}

function renderRefDeckList() {
  const container = $("refDeckList");
  const filter = ($("refSearchInput")?.value ?? "").trim().toLowerCase();
  if (!state.lastScanInfo) return;

  const activeTheme = getActiveThemeRecord();
  const activeSourcePath = activeTheme?.sourceMeta?.sourcePath ?? null;

  const filtered = state.scannedDecks.filter((d) => {
    if (!filter) return true;
    const hay = `${d.displayName} ${d.themeName} ${d.majorFont} ${d.minorFont}`.toLowerCase();
    return hay.includes(filter);
  });

  container.innerHTML = "";
  if (filtered.length === 0) {
    container.innerHTML = `<p class="hint">조건에 일치하는 .pptx 파일이 없습니다.</p>`;
    return;
  }

  for (const deck of filtered) {
    const isActive = activeSourcePath && activeSourcePath === deck.filePath;
    const isProtectedCom = deck.status === "protected" && state.comBridgeAvailable;
    const card = document.createElement("div");
    card.className = `ref-card${
      deck.status === "ready"
        ? ""
        : isProtectedCom
          ? " protected-extractable"
          : " disabled"
    }${isActive ? " active" : ""}`;
    card.dataset.filePath = deck.filePath;

    const kindBadge = String(deck.fileKind ?? "pptx").toUpperCase();
    const thumbHtml = deck.thumbnailDataUrl
      ? `<img class="ref-thumb" src="${deck.thumbnailDataUrl}" alt="${escapeHtml(deck.displayName)}"/>`
      : `<div class="ref-thumb-placeholder">${isProtectedCom ? "RMS" : escapeHtml(kindBadge)}</div>`;

    const swatchesHtml = (deck.swatches ?? [])
      .slice(0, 5)
      .map((hex) => `<span class="swatch" style="background:#${String(hex).replace(/^#/, "")}"></span>`)
      .join("");

    const statusMeta =
      deck.status === "ready"
        ? deck.fileKind === "thmx"
          ? `Office 테마 (.thmx) · ${escapeHtml(deck.majorFont || deck.themeName || "Theme")}`
          : `${deck.slideCount}장 · ${deck.sizeMb}MB · ${escapeHtml(deck.majorFont || "Theme")}`
        : isProtectedCom
          ? `${deck.sizeMb}MB · PowerPoint COM으로 디자인 DNA만 안전 추출 가능`
          : escapeHtml(deck.reason ?? deck.status);

    const actionHtml =
      deck.status === "ready"
        ? `<button class="btn compact ${isActive ? "primary" : "secondary"}" type="button" data-apply-ref="1">${isActive ? "적용됨" : "적용"}</button>`
        : isProtectedCom
          ? `<div class="ref-actions"><span class="ref-status-pill protected">보호·RMS</span><button class="btn compact ${isActive ? "primary" : "secondary"}" type="button" data-extract-com="1">${isActive ? "적용됨" : "PowerPoint로 추출"}</button></div>`
          : `<span class="ref-status-pill ${deck.status}">${deck.status === "protected" ? "보호·암호화" : "읽기 불가"}</span>`;

    card.innerHTML = `
      <div class="ref-card-top">
        ${thumbHtml}
        <div class="ref-info">
          <div class="ref-title">${escapeHtml(deck.displayName)}</div>
          <div class="ref-sub">${statusMeta}</div>
        </div>
      </div>
      <div class="ref-card-foot">
        <div class="swatches">${swatchesHtml}</div>
        ${actionHtml}
      </div>
    `;

    const applyBtn = card.querySelector("[data-apply-ref]");
    if (applyBtn) {
      applyBtn.addEventListener("click", () => applyLocalReferenceDeck(deck.filePath, deck.displayName));
    }
    const comBtn = card.querySelector("[data-extract-com]");
    if (comBtn) {
      comBtn.addEventListener("click", async () => {
        comBtn.disabled = true;
        const origLabel = comBtn.textContent;
        comBtn.textContent = "추출 중...";
        try {
          await applyLocalReferenceDeck(deck.filePath, deck.displayName, { viaCom: true });
        } finally {
          comBtn.disabled = false;
          comBtn.textContent = origLabel;
        }
      });
    }
    container.appendChild(card);
  }
}

function renderDesignDnaInspector() {
  const theme = getActiveThemeRecord();
  if (!theme) return;

  const layout = theme.layout ?? {};
  const fonts = theme.fonts ?? {};
  const typo = theme.typography ?? {};
  const meta = theme.sourceMeta ?? null;

  $("dnaThemeTitle").textContent = theme.name ?? theme.id;
  const methodBadge = !meta?.extracted
    ? "Preset"
    : meta.extractionMethod === "powerpoint-com-design-only"
      ? "COM DNA v2"
      : meta.sourceKind === "thmx"
        ? "THMX v2"
        : meta.sourceKind === "potx"
          ? "POTX v2"
          : `DNA v${theme.profileVersion ?? 2}`;
  $("dnaVersionChip").textContent = methodBadge;

  const swatchEl = $("dnaSwatches");
  const swatches = theme.swatches ?? [
    theme.palette?.lt1,
    theme.palette?.dk1,
    theme.palette?.accent1,
    theme.palette?.accent2,
    theme.palette?.accent3,
  ].filter(Boolean);
  swatchEl.innerHTML = swatches
    .map((hex) => {
      const h = String(hex).replace(/^#/, "").toUpperCase();
      return `<span class="dna-swatch-chip"><span class="swatch" style="width:12px;height:12px;background:#${h}"></span>#${h}</span>`;
    })
    .join("");

  const coverBgInfo = meta?.coverBackgroundInfo;
  const metrics = [
    { label: "Latin Display / Body", val: `${fonts.latinDisplay ?? fonts.latinFallbackSans ?? "Segoe UI"} / ${fonts.latinBody ?? fonts.latinFallbackSans ?? "Segoe UI"}` },
    { label: "한글 페어링 (EA)", val: `${fonts.sansDisplay ?? "Pretendard"}` },
    { label: "여백 · 푸터", val: `${layout.marginXIn ?? 0.72}" · ${layout.footerStyle === "left-number" ? "좌측 번호" : "좌우 분할"}` },
    { label: "카드 보더 · 반경", val: `${layout.cardBorderWidthPt ?? 0.65}pt · adj ${layout.cardRadius ?? 7500}` },
    { label: "명암 리듬", val: `표지 ${layout.coverDark ? "Dark" : "Light"} / 본문 ${layout.contentDark ? "Dark" : "Light"}` },
    { label: "타이포 스케일", val: `제목 ${typo.slideTitlePt ?? 30}pt · 본문 ${typo.bodyPt ?? 12.5}pt` },
    ...(coverBgInfo
      ? [{ label: "표지 배경 이미지", val: `Slide ${coverBgInfo.sourceSlideNumber} · ${coverBgInfo.sourcePart || coverBgInfo.ext}` }]
      : []),
  ];
  $("dnaMetaGrid").innerHTML = metrics
    .map((m) => `<div class="dna-metric"><div class="dna-metric-label">${escapeHtml(m.label)}</div><div class="dna-metric-val">${escapeHtml(m.val)}</div></div>`)
    .join("");

  const sourceCtrl = $("dnaSourceControls");
  const canReextract = Boolean(meta?.sourcePath || state.lastBrowserPacket);
  if (meta?.extracted && canReextract) {
    sourceCtrl.style.display = "flex";
    const masterSel = $("dnaMasterSelect");
    const masters = meta.masters ?? [];
    masterSel.innerHTML = masters.length > 0
      ? masters
          .map(
            (m) =>
              `<option value="${m.index}"${m.index === (meta.activeMasterIndex ?? 0) ? " selected" : ""}>#${m.index + 1} ${escapeHtml(m.themeName)} (${m.slideCount}장, 레이아웃 ${m.layoutCount})</option>`,
          )
          .join("")
      : `<option value="0">기본 마스터 (#1)</option>`;
    $("dnaCoverSlide").value = String(meta.coverSlideNumber ?? 1);
    $("dnaContentSlide").value = meta.contentSlideNumber ? String(meta.contentSlideNumber) : "";
  } else {
    sourceCtrl.style.display = "none";
  }

  // Sync instant tweak checkboxes & cover background selector
  $("tweakCoverDark").checked = Boolean(layout.coverDark);
  const bgCandidates = getCoverBgCandidates();
  const bgSelect = $("dnaCoverBgSource");
  if (bgSelect) {
    bgSelect.innerHTML = [
      `<option value="">활성 테마 기본값 (없으면 단색/그라데이션)</option>`,
      ...bgCandidates.map(
        (prof) =>
          `<option value="${escapeHtml(prof.id)}"${prof.id === state.pinnedCoverBgThemeId ? " selected" : ""}>고정: ${escapeHtml(prof.name)}</option>`,
      ),
    ].join("");
    bgSelect.value = state.pinnedCoverBgThemeId || "";
  }
  const activeHasOwnBg = Boolean(theme.surfaces?.coverBackgroundImage?.dataUrl || meta?.coverBackgroundInfo);
  const hasPinnedBg = Boolean(
    state.pinnedCoverBgThemeId && state.customThemesById.get(state.pinnedCoverBgThemeId)?.surfaces?.coverBackgroundImage?.dataUrl,
  );
  const hasAnyCoverBg = activeHasOwnBg || bgCandidates.length > 0;
  $("tweakUseCoverBg").disabled = !hasAnyCoverBg;
  $("tweakUseCoverBg").checked = (activeHasOwnBg && layout.useCoverBackgroundImage !== false) || hasPinnedBg;
  $("tweakContentDark").checked = Boolean(layout.contentDark);
  $("tweakCardShadow").checked = layout.cardShadowEnabled !== false;
  $("tweakSerifPairing").checked = typo.serifPairing !== false;
  $("tweakKoFont").value = fonts.sansDisplay ?? "Pretendard";

  // Enable Mode B export option visually only when a non-encrypted local .pptx/.potx template path is available
  const modeSel = $("exportModeSelect");
  const modeBOpt = modeSel?.querySelector('option[value="template-master"]');
  if (modeBOpt) {
    const hasLocalTemplate = Boolean(meta?.sourcePath) && meta?.templateCompatible !== false;
    modeBOpt.disabled = !hasLocalTemplate;
    modeBOpt.textContent = hasLocalTemplate
      ? "Mode B: 원본 마스터 상속 (.pptx/.potx)"
      : meta?.extractionMethod === "powerpoint-com-design-only"
        ? "Mode B 불가 (RMS 파일은 Mode A 디자인 DNA 전용)"
        : "Mode B: 원본 마스터 상속 (일반 .pptx/.potx 폴더 스캔 필요)";
    if (!hasLocalTemplate && modeSel.value === "template-master") {
      modeSel.value = "design-dna";
    }
  }
}

function syncEditorToActiveSlide() {
  const slides = state.ir?.slides ?? [];
  const slide = slides[state.activeSlideIndex];
  if (!slide) return;

  $("stageCounter").textContent = `${state.activeSlideIndex + 1} / ${slides.length}`;
  $("deckTitleDisplay").textContent = state.ir.meta?.title ?? "FDAI Keynote Deck";
  $("fieldArchetype").value = slide.archetype ?? "";
  $("fieldTransition").value = typeof slide.transition === "string" ? slide.transition : (slide.transition?.type ?? "fade");
  $("fieldEyebrow").value = slide.eyebrow ?? "";
  $("fieldTitle").value = titleRunsToMarkup(slide.title);
  $("brandSubtitleGroup").style.display = slide.archetype === "cover" ? "flex" : "none";
  $("fieldBrandSubtitle").value = slide.brandSubtitle ?? "";
  $("fieldSubtitle").value = typeof slide.subtitle === "string" ? slide.subtitle : titleRunsToMarkup(slide.subtitle);
  $("coverNoteGroup").style.display = slide.archetype === "cover" ? "flex" : "none";
  $("fieldCoverNote").value = slide.coverNote ?? "";
  $("fieldFooter").value = slide.footer ?? "";
  $("fieldNotes").value = slide.speakerNotes ?? "";
  $("irJsonEditor").value = JSON.stringify(state.ir, null, 2);
}

function renderPolicySummary() {
  const el = $("policySummary");
  const p = state.policy;
  if (!p) {
    el.innerHTML = "";
    return;
  }
  const rules = [
    ...(p.termReplacements ?? []).map(
      (r) => `<div class="policy-rule"><strong>[${r.severity.toUpperCase()}]</strong> "${r.avoid}" -&gt; <strong>"${r.prefer}"</strong></div>`,
    ),
    ...(p.overstatementPatterns ?? []).map(
      (r) => `<div class="policy-rule"><strong>[${r.severity.toUpperCase()}]</strong> 과장 패턴 /${r.pattern}/ -&gt; ${r.suggestion}</div>`,
    ),
  ];
  el.innerHTML = rules.join("");
}

function renderGates() {
  const factBadge = $("factGateBadge");
  const copyBadge = $("copyGateBadge");
  const factList = $("factFindingsList");
  const copyList = $("copyFindingsList");

  const fr = state.lastFactReport;
  if (fr) {
    $("factFindingsCount").textContent = String(fr.findings?.length ?? 0);
    if (fr.passed) {
      factBadge.className = "gate-pill ok";
      factBadge.textContent = `Fact-Check PASS (${fr.slides?.length ?? 0} slides)`;
      factList.innerHTML = `<div class="finding-card ok">모든 슬라이드 수치가 facts.json 기준과 일치합니다.</div>`;
    } else {
      factBadge.className = "gate-pill err";
      factBadge.textContent = `Fact-Check FAIL (${fr.findings.length})`;
      factList.innerHTML = fr.findings
        .map((f) => `<div class="finding-card err">${f.detail}</div>`)
        .join("");
    }
  }

  const cr = state.lastCopyReport;
  if (cr) {
    $("copyFindingsCount").textContent = String(cr.findings?.length ?? 0);
    if (cr.errorCount > 0) {
      copyBadge.className = "gate-pill err";
      copyBadge.textContent = `Copy-Guard ERROR (${cr.errorCount})`;
    } else if (cr.warningCount > 0) {
      copyBadge.className = "gate-pill warn";
      copyBadge.textContent = `Copy-Guard WARN (${cr.warningCount})`;
    } else {
      copyBadge.className = "gate-pill ok";
      copyBadge.textContent = "Copy-Guard PASS";
    }

    if ((cr.findings?.length ?? 0) === 0) {
      copyList.innerHTML = `<div class="finding-card ok">과장 표현이나 비권장 용어가 발견되지 않았습니다.</div>`;
    } else {
      copyList.innerHTML = "";
      for (const f of cr.findings) {
        const card = document.createElement("div");
        card.className = `finding-card ${f.severity === "error" ? "err" : "warn"}`;
        card.innerHTML = `<div>${f.detail}</div>`;
        if (f.kind === "terminology" && f.matched && f.prefer) {
          const fixBtn = document.createElement("button");
          fixBtn.type = "button";
          fixBtn.className = "btn secondary";
          fixBtn.textContent = `"${f.matched}" -> "${f.prefer}" 일괄 치환`;
          fixBtn.addEventListener("click", () => {
            const replaced = JSON.stringify(state.ir).replaceAll(f.matched, f.prefer);
            state.ir = JSON.parse(replaced);
            syncEditorToActiveSlide();
            renderSlideList();
            requestPreview();
            showToast(`"${f.prefer}" 용어로 치환했습니다.`);
          });
          card.appendChild(fixBtn);
        }
        copyList.appendChild(card);
      }
    }
  }
}

function buildScaledPreviewDoc(html, slideNumber, mode) {
  if (mode === "grid") {
    return html.replace(
      "</head>",
      `<style>
        body { padding: 16px; background: #f1f5f9; }
        .ps-header { display: none; }
        .ps-deck { display: grid; grid-template-columns: repeat(auto-fill, minmax(460px, 1fr)); gap: 18px; align-items: start; }
        .ps-slide-card { width: 100%; overflow: hidden; }
        .ps-slide { transform-origin: top left; }
        .ps-notes { background: #ffffff; color: #334155; border-color: #e2e8f0; }
      </style>
      <script>
        function fitGrid() {
          document.querySelectorAll('.ps-slide-card').forEach((card) => {
            const slide = card.querySelector('.ps-slide');
            const w = card.clientWidth;
            const scale = w / 1536;
            slide.style.transform = 'scale(' + scale + ')';
            slide.style.marginBottom = (-864 * (1 - scale)) + 'px';
          });
        }
        window.addEventListener('load', fitGrid);
        window.addEventListener('resize', fitGrid);
      </script></head>`,
    );
  }

  return html.replace(
    "</head>",
    `<style>
      html, body { margin: 0; padding: 0; width: 100%; height: 100%; overflow: hidden; background: #ffffff; }
      .ps-header, .ps-notes { display: none !important; }
      .ps-deck { display: block; width: 100%; height: 100%; }
      .ps-slide-card { display: none; width: 100%; height: 100%; }
      .ps-slide-card[data-slide="${slideNumber}"] { display: block; }
      .ps-slide { transform-origin: top left; border-radius: 0 !important; box-shadow: none !important; }
    </style>
    <script>
      function fitSingle() {
        const s = document.querySelector('.ps-slide-card[data-slide="${slideNumber}"] .ps-slide');
        if (!s) return;
        const scale = Math.min(window.innerWidth / 1536, window.innerHeight / 864);
        s.style.transform = 'scale(' + scale + ')';
      }
      window.addEventListener('load', fitSingle);
      window.addEventListener('resize', fitSingle);
    </script></head>`,
  );
}

function updateIframeSlideView() {
  if (!state.lastPreviewHtml) return;
  const frame = $("previewFrame");
  const viewport = $("canvasViewport");
  viewport.classList.toggle("grid-mode", state.viewMode === "grid");
  frame.srcdoc = buildScaledPreviewDoc(
    state.lastPreviewHtml,
    state.activeSlideIndex + 1,
    state.viewMode,
  );
}

async function requestPreview() {
  if (!state.ir) return;
  const customTheme = state.customThemesById.get(state.ir.theme) ?? null;
  const payloadIr = buildRequestIr();
  const resp = await fetch("/api/preview", {
    method: "POST",
    headers: { "Content-Type": "application/json" },
    body: JSON.stringify({
      ir: payloadIr,
      facts: state.facts,
      policy: state.policy,
      themeId: state.ir.theme,
      customTheme,
    }),
  });
  const data = await resp.json();
  if (!resp.ok || !data.ok) {
    showToast(`프리뷰 오류: ${data.error ?? resp.statusText}`);
    return;
  }
  state.lastPreviewHtml = data.html;
  state.lastFactReport = data.factReport;
  state.lastCopyReport = data.copyReport;
  renderGates();
  updateIframeSlideView();
}

function schedulePreview() {
  clearTimeout(previewTimer);
  previewTimer = setTimeout(() => {
    requestPreview();
  }, 220);
}

async function handlePptxStyleImport(file) {
  if (!file) return;
  const status = $("importStatus");
  const sizeMb = (file.size / (1024 * 1024)).toFixed(1);
  status.textContent = `"${file.name}" (${sizeMb}MB) ZIP 구조 분석 중...`;
  try {
    let data;
    if (typeof DecompressionStream === "function") {
      state.lastBrowserFile = file;
      const packet = await extractDesignPacketFromFile(file, { coverSlideNumber: 1 });
      state.lastBrowserPacket = packet;
      const resp = await fetch("/api/import-style-packet", {
        method: "POST",
        headers: { "Content-Type": "application/json" },
        body: JSON.stringify(packet),
      });
      data = await resp.json();
      if (!resp.ok || !data.ok) {
        throw new Error(data.error ?? resp.statusText);
      }
    } else {
      const buf = await file.arrayBuffer();
      const resp = await fetch("/api/import-style", {
        method: "POST",
        headers: {
          "Content-Type": "application/octet-stream",
          "X-Style-Name": encodeURIComponent(file.name),
        },
        body: buf,
      });
      data = await resp.json();
      if (!resp.ok || !data.ok) {
        throw new Error(data.error ?? resp.statusText);
      }
    }

    state.themes = data.themes;
    state.customThemesById.set(data.stylePack.id, data.stylePack);
    if (data.stylePack.surfaces?.coverBackgroundImage?.dataUrl) {
      state.pinnedCoverBgThemeId = data.stylePack.id;
    }
    state.ir.theme = data.stylePack.id;
    $("irJsonEditor").value = JSON.stringify(state.ir, null, 2);
    renderStyleList();
    renderRefDeckList();
    renderDesignDnaInspector();
    await requestPreview();
    status.textContent = `적용 완료: ${data.stylePack.name} (${data.stylePack.sourceMeta?.totalSlides ?? 0}장 분석)`;
    showToast(`예시 PPTX 디자인 적용 완료: ${data.stylePack.name}`);
  } catch (err) {
    status.textContent = `분석 실패: ${err.message}`;
    showToast(`추출 실패: ${err.message}`);
  }
}

async function handleScanFolder(dirPath) {
  const clean = String(dirPath ?? "").trim();
  if (!clean) {
    showToast("폴더 경로를 입력해 주세요.");
    return;
  }
  const btn = $("scanFolderBtn");
  const summary = $("refScanSummary");
  btn.disabled = true;
  summary.textContent = "스캔 중...";
  try {
    const resp = await fetch("/api/reference-decks/scan", {
      method: "POST",
      headers: { "Content-Type": "application/json" },
      body: JSON.stringify({ dirPath: clean }),
    });
    const data = await resp.json();
    if (!resp.ok || !data.ok) {
      throw new Error(data.error ?? resp.statusText);
    }
    if (data.comBridgeAvailable !== undefined) {
      state.comBridgeAvailable = Boolean(data.comBridgeAvailable);
    }
    state.lastScanInfo = data.scan;
    state.scannedDecks = data.scan.items ?? [];
    const comNote =
      state.comBridgeAvailable && data.scan.protectedCount > 0
        ? ` (RMS ${data.scan.protectedCount}개 COM 추출 가능)`
        : "";
    summary.textContent = `가능 ${data.scan.readyCount} / 전체 ${data.scan.total}`;
    renderRefDeckList();
    showToast(`${data.scan.folderName}: 일반 ${data.scan.readyCount}개${comNote}를 찾았습니다.`);
  } catch (err) {
    summary.textContent = "오류";
    $("refDeckList").innerHTML = `<p class="hint">폴더 스캔 실패: ${escapeHtml(err.message)}</p>`;
    showToast(`폴더 스캔 실패: ${err.message}`);
  } finally {
    btn.disabled = false;
  }
}

async function applyLocalReferenceDeck(filePath, displayName, overrides = {}) {
  const status = $("importStatus");
  const isCom = Boolean(overrides.viaCom);
  status.textContent = isCom
    ? `"${displayName}" PowerPoint COM 디자인 DNA 추출 중 (본문 미접근)...`
    : `"${displayName}" Design DNA 추출 중...`;
  try {
    const endpoint = isCom ? "/api/reference-decks/extract-com" : "/api/reference-decks/extract";
    const resp = await fetch(endpoint, {
      method: "POST",
      headers: { "Content-Type": "application/json" },
      body: JSON.stringify({
        filePath,
        name: displayName,
        ...overrides,
      }),
    });
    const data = await resp.json();
    if (!resp.ok || !data.ok) {
      throw new Error(data.error ?? resp.statusText);
    }
    state.themes = data.themes;
    state.customThemesById.set(data.stylePack.id, data.stylePack);
    if (data.stylePack.surfaces?.coverBackgroundImage?.dataUrl) {
      state.pinnedCoverBgThemeId = data.stylePack.id;
    }
    state.ir.theme = data.stylePack.id;
    $("irJsonEditor").value = JSON.stringify(state.ir, null, 2);
    renderStyleList();
    renderRefDeckList();
    renderDesignDnaInspector();
    await requestPreview();
    status.textContent = isCom
      ? `PowerPoint COM 디자인 추출 완료: ${data.stylePack.name} (Mode A 적용)`
      : `적용 완료: ${data.stylePack.name}`;
    showToast(isCom ? `COM 디자인 적용: ${data.stylePack.name}` : `예시 스타일 적용: ${data.stylePack.name}`);
  } catch (err) {
    status.textContent = `추출 실패: ${err.message}`;
    showToast(`추출 실패: ${err.message}`);
  }
}

async function applyInstantDesignTweaks() {
  const activeId = state.ir?.theme ?? "copilot-luminous";
  const base = state.customThemesById.get(activeId);
  if (!base) {
    // Builtin preset selected: pull full spec by tweaking a lightweight patch on custom copy only when extracted,
    // or inform user for builtin presets if full palette isn't cached locally.
    showToast("미세 조정은 예시 PPTX를 적용한 프로파일에서 즉시 반영됩니다.");
    return;
  }
  const patched = structuredClone(base);
  patched.layout = {
    ...(patched.layout ?? {}),
    coverDark: $("tweakCoverDark").checked,
    useCoverBackgroundImage: $("tweakUseCoverBg").checked,
    contentDark: $("tweakContentDark").checked,
    chapterDark: $("tweakCoverDark").checked,
    archDark: $("tweakContentDark").checked || $("tweakCoverDark").checked,
    cardShadowEnabled: $("tweakCardShadow").checked,
  };
  patched.typography = {
    ...(patched.typography ?? {}),
    serifPairing: $("tweakSerifPairing").checked,
  };
  const koFont = $("tweakKoFont").value;
  patched.fonts = {
    ...(patched.fonts ?? {}),
    sansDisplay: koFont,
    sansBody: koFont,
  };
  state.customThemesById.set(patched.id, patched);
  renderDesignDnaInspector();
  await requestPreview();
}

async function handleRefreshCaptures() {
  const btn = $("refreshCapturesBtn");
  if (!btn) return;
  btn.disabled = true;
  btn.textContent = "캡처 중...";
  try {
    const resp = await fetch("/api/captures/refresh", {
      method: "POST",
      headers: { "Content-Type": "application/json" },
      body: JSON.stringify({
        ir: state.ir,
        consoleBaseUrl: state.consoleBaseUrl || "http://127.0.0.1:5290",
      }),
    });
    const data = await resp.json();
    if (!resp.ok || !data.ok) {
      throw new Error(data.error ?? "라이브 콘솔 캡처 실패");
    }
    state.cachedCaptures = data.cachedCaptures ?? {};
    await requestPreview();
    showToast(`FDAI 콘솔 라이브 캡처 완료 (${data.liveCount}/${data.totalCount} 화면 반영)`);
  } catch (err) {
    showToast(`콘솔 캡처 실패: ${err.message}`);
  } finally {
    btn.disabled = false;
    btn.textContent = "콘솔 캡처";
  }
}

async function handleExportPptx() {
  const btn = $("exportPptxBtn");
  btn.disabled = true;
  btn.textContent = "PPTX 생성 중...";
  try {
    const customTheme = state.customThemesById.get(state.ir.theme) ?? null;
    const exportMode = $("exportModeSelect")?.value ?? "design-dna";
    const templateSourcePath = customTheme?.sourceMeta?.sourcePath ?? null;
    const preserveTemplateBackground = Boolean($("tweakPreserveBg")?.checked);

    const resp = await fetch("/api/export", {
      method: "POST",
      headers: { "Content-Type": "application/json" },
      body: JSON.stringify({
        ir: buildRequestIr(),
        facts: state.facts,
        policy: state.policy,
        themeId: state.ir.theme,
        customTheme,
        strictPolicy: true,
        exportMode,
        templateSourcePath,
        preserveTemplateBackground,
      }),
    });
    if (!resp.ok) {
      const errData = await resp.json().catch(() => ({ error: resp.statusText }));
      throw new Error(errData.error ?? "Export failed");
    }
    const blob = await resp.blob();
    const url = URL.createObjectURL(blob);
    const a = document.createElement("a");
    a.href = url;
    const suffix = exportMode === "template-master" ? "inherited" : "dna";
    a.download = `${state.ir.theme || "fdai"}-${suffix}.pptx`;
    document.body.appendChild(a);
    a.click();
    a.remove();
    URL.revokeObjectURL(url);
    showToast(`PPTX 파일이 생성되었습니다 (${exportMode === "template-master" ? "Mode B 원본 마스터 상속" : "Mode A Design DNA"}).`);
  } catch (err) {
    showToast(`내보내기 차단: ${err.message}`);
  } finally {
    btn.disabled = false;
    btn.textContent = "PPTX 내보내기";
  }
}

function wireEvents() {
  document.querySelectorAll("[data-rail-tab]").forEach((btn) => {
    btn.addEventListener("click", () => {
      const tab = btn.dataset.railTab;
      document.querySelectorAll("[data-rail-tab]").forEach((b) => b.classList.toggle("active", b === btn));
      document.querySelectorAll(".rail-pane").forEach((p) => p.classList.toggle("active", p.id === `rail-${tab}`));
    });
  });

  document.querySelectorAll("[data-insp-tab]").forEach((btn) => {
    btn.addEventListener("click", () => {
      const tab = btn.dataset.inspTab;
      document.querySelectorAll("[data-insp-tab]").forEach((b) => b.classList.toggle("active", b === btn));
      document.querySelectorAll(".insp-pane").forEach((p) => p.classList.toggle("active", p.id === `insp-${tab}`));
    });
  });

  $("prevSlideBtn").addEventListener("click", () => {
    if (state.activeSlideIndex > 0) {
      state.activeSlideIndex -= 1;
      syncEditorToActiveSlide();
      renderSlideList();
      updateIframeSlideView();
    }
  });

  $("nextSlideBtn").addEventListener("click", () => {
    if (state.activeSlideIndex < (state.ir?.slides?.length ?? 1) - 1) {
      state.activeSlideIndex += 1;
      syncEditorToActiveSlide();
      renderSlideList();
      updateIframeSlideView();
    }
  });

  $("viewSingleBtn").addEventListener("click", () => {
    state.viewMode = "single";
    $("viewSingleBtn").classList.add("active");
    $("viewGridBtn").classList.remove("active");
    updateIframeSlideView();
  });

  $("viewGridBtn").addEventListener("click", () => {
    state.viewMode = "grid";
    $("viewGridBtn").classList.add("active");
    $("viewSingleBtn").classList.remove("active");
    updateIframeSlideView();
  });

  $("duplicateSlideBtn").addEventListener("click", () => {
    const slides = state.ir?.slides ?? [];
    const current = slides[state.activeSlideIndex];
    if (!current) return;
    const copy = structuredClone(current);
    copy.id = `${current.id}-copy-${slides.length + 1}`;
    slides.splice(state.activeSlideIndex + 1, 0, copy);
    state.activeSlideIndex += 1;
    syncEditorToActiveSlide();
    renderSlideList();
    requestPreview();
    showToast("현재 슬라이드를 복제했습니다.");
  });

  const bindSlideField = (elId, updater) => {
    $(elId).addEventListener("input", (e) => {
      const slide = state.ir?.slides?.[state.activeSlideIndex];
      if (!slide) return;
      updater(slide, e.target.value);
      $("irJsonEditor").value = JSON.stringify(state.ir, null, 2);
      renderSlideList();
      schedulePreview();
    });
  };

  bindSlideField("fieldTransition", (s, v) => { s.transition = v; });
  bindSlideField("fieldEyebrow", (s, v) => { s.eyebrow = v; });
  bindSlideField("fieldTitle", (s, v) => { s.title = markupToTitleRuns(v); });
  bindSlideField("fieldBrandSubtitle", (s, v) => { s.brandSubtitle = v; });
  bindSlideField("fieldSubtitle", (s, v) => { s.subtitle = v; });
  bindSlideField("fieldCoverNote", (s, v) => { s.coverNote = v; });
  bindSlideField("fieldFooter", (s, v) => { s.footer = v; });
  bindSlideField("fieldNotes", (s, v) => { s.speakerNotes = v; });

  $("applyJsonBtn").addEventListener("click", () => {
    const status = $("jsonStatus");
    try {
      const parsed = JSON.parse($("irJsonEditor").value);
      if (!Array.isArray(parsed.slides) || parsed.slides.length === 0) {
        throw new Error("slides array must be non-empty.");
      }
      state.ir = parsed;
      state.activeSlideIndex = Math.min(state.activeSlideIndex, parsed.slides.length - 1);
      syncEditorToActiveSlide();
      renderSlideList();
      renderStyleList();
      requestPreview();
      status.textContent = "JSON 반영 완료";
    } catch (err) {
      status.textContent = `JSON 오류: ${err.message}`;
    }
  });

  $("pptxImportBtn").addEventListener("click", () => $("pptxImportInput").click());
  $("pptxImportInput").addEventListener("change", (e) => {
    const file = e.target.files?.[0];
    handlePptxStyleImport(file);
    e.target.value = "";
  });

  const dropZone = $("importDropZone");
  dropZone.addEventListener("dragover", (e) => {
    e.preventDefault();
    dropZone.classList.add("dragover");
  });
  dropZone.addEventListener("dragleave", () => dropZone.classList.remove("dragover"));
  dropZone.addEventListener("drop", (e) => {
    e.preventDefault();
    dropZone.classList.remove("dragover");
    const file = e.dataTransfer?.files?.[0];
    if (file) handlePptxStyleImport(file);
  });

  $("copyPromptPolicyBtn").addEventListener("click", async () => {
    try {
      await navigator.clipboard.writeText(state.policyPromptBlock);
      showToast("Editorial Policy 프롬프트 블록을 클립보드에 복사했습니다.");
    } catch {
      showToast("클립보드 복사가 제한되어 콘솔에 출력했습니다.");
      console.log(state.policyPromptBlock);
    }
  });

  $("scanFolderBtn").addEventListener("click", () => handleScanFolder($("refDirInput").value));
  $("refDirInput").addEventListener("keydown", (e) => {
    if (e.key === "Enter") handleScanFolder($("refDirInput").value);
  });
  $("refSearchInput").addEventListener("input", () => renderRefDeckList());

  $("reextractProfileBtn").addEventListener("click", async () => {
    const theme = getActiveThemeRecord();
    const masterIndex = Number($("dnaMasterSelect").value ?? 0);
    const coverSlideNumber = Number($("dnaCoverSlide").value || 1);
    const contentRaw = $("dnaContentSlide").value.trim();
    const contentSlideNumber = contentRaw ? Number(contentRaw) : undefined;
    if (theme?.sourceMeta?.sourcePath) {
      await applyLocalReferenceDeck(theme.sourceMeta.sourcePath, theme.name, {
        masterIndex,
        coverSlideNumber,
        contentSlideNumber,
        viaCom: theme.sourceMeta.extractionMethod === "powerpoint-com-design-only",
      });
    } else if (state.lastBrowserFile || state.lastBrowserPacket) {
      const packet = state.lastBrowserFile
        ? await extractDesignPacketFromFile(state.lastBrowserFile, { coverSlideNumber })
        : state.lastBrowserPacket;
      state.lastBrowserPacket = packet;
      const resp = await fetch("/api/import-style-packet", {
        method: "POST",
        headers: { "Content-Type": "application/json" },
        body: JSON.stringify({
          ...packet,
          masterIndex,
          coverSlideNumber,
          contentSlideNumber,
        }),
      });
      const data = await resp.json();
      if (resp.ok && data.ok) {
        state.themes = data.themes;
        state.customThemesById.set(data.stylePack.id, data.stylePack);
        state.ir.theme = data.stylePack.id;
        renderStyleList();
        renderDesignDnaInspector();
        await requestPreview();
        showToast("선택한 마스터/슬라이드 기준으로 재추출했습니다.");
      }
    }
  });

  ["tweakCoverDark", "tweakContentDark", "tweakCardShadow", "tweakSerifPairing", "tweakKoFont"].forEach((id) => {
    $(id).addEventListener("change", () => applyInstantDesignTweaks());
  });

  $("tweakUseCoverBg").addEventListener("change", async () => {
    const enabled = $("tweakUseCoverBg").checked;
    const activeTheme = getActiveThemeRecord();
    const activeHasOwnBg = Boolean(activeTheme?.surfaces?.coverBackgroundImage?.dataUrl);
    if (!enabled) {
      state.pinnedCoverBgThemeId = "";
      persistUserSettings({ pinnedCoverBgThemeId: "" });
      if (activeHasOwnBg) {
        await applyInstantDesignTweaks();
        return;
      }
    } else if (!activeHasOwnBg) {
      const firstBg = getCoverBgCandidates()[0];
      if (firstBg) {
        state.pinnedCoverBgThemeId = firstBg.id;
        persistUserSettings({ pinnedCoverBgThemeId: firstBg.id });
      }
    } else {
      state.pinnedCoverBgThemeId = activeTheme.id;
      persistUserSettings({ pinnedCoverBgThemeId: activeTheme.id });
      await applyInstantDesignTweaks();
      return;
    }
    renderDesignDnaInspector();
    await requestPreview();
  });

  $("dnaCoverBgSource").addEventListener("change", async (e) => {
    state.pinnedCoverBgThemeId = String(e.target.value ?? "");
    persistUserSettings({ pinnedCoverBgThemeId: state.pinnedCoverBgThemeId });
    renderDesignDnaInspector();
    await requestPreview();
  });

  $("refreshCapturesBtn")?.addEventListener("click", handleRefreshCaptures);
  $("exportPptxBtn").addEventListener("click", handleExportPptx);
}

async function init() {
  wireEvents();
  const resp = await fetch("/api/bootstrap");
  const data = await resp.json();
  state.ir = data.ir;
  state.facts = data.facts;
  state.policy = data.policy;
  state.policyPromptBlock = data.policyPromptBlock;
  state.themes = data.themes;
  state.comBridgeAvailable = Boolean(data.comBridgeAvailable);
  state.cachedCaptures = data.cachedCaptures ?? {};
  if (data.userSettings?.consoleBaseUrl) {
    state.consoleBaseUrl = data.userSettings.consoleBaseUrl;
  }
  for (const prof of data.cachedProfiles ?? []) {
    state.customThemesById.set(prof.id, prof);
  }
  const preferredThemeId = data.userSettings?.activeThemeId;
  if (
    preferredThemeId &&
    (state.customThemesById.has(preferredThemeId) || state.themes.some((t) => t.id === preferredThemeId))
  ) {
    state.ir.theme = preferredThemeId;
  }
  const savedPinnedBgId = data.userSettings?.pinnedCoverBgThemeId;
  if (savedPinnedBgId && state.customThemesById.get(savedPinnedBgId)?.surfaces?.coverBackgroundImage?.dataUrl) {
    state.pinnedCoverBgThemeId = savedPinnedBgId;
  } else if (state.customThemesById.get(state.ir.theme)?.surfaces?.coverBackgroundImage?.dataUrl) {
    state.pinnedCoverBgThemeId = state.ir.theme;
  }
  if (data.userSettings?.referenceDir) {
    $("refDirInput").value = data.userSettings.referenceDir;
  }

  renderSlideList();
  renderStyleList();
  renderPolicySummary();
  renderDesignDnaInspector();
  syncEditorToActiveSlide();
  await requestPreview();

  if (data.userSettings?.referenceDir) {
    handleScanFolder(data.userSettings.referenceDir);
  }
}

init().catch((err) => {
  showToast(`초기화 오류: ${err.message}`);
});
