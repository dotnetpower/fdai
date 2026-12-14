/** Frontend controller for FDAI PPTX Studio SPA. */

const state = {
  ir: null,
  facts: null,
  policy: null,
  policyPromptBlock: "",
  themes: [],
  customThemesById: new Map(),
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
  el._t = setTimeout(() => el.classList.remove("show"), 2600);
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
  const activeId = state.ir?.theme ?? "copilot-luminous";
  list.innerHTML = "";

  for (const theme of state.themes) {
    const card = document.createElement("button");
    card.type = "button";
    card.className = `style-card${theme.id === activeId ? " active" : ""}`;
    card.dataset.themeId = theme.id;

    const swatchesHtml = (theme.swatches ?? [])
      .map((hex) => `<span class="swatch" style="background:#${String(hex).replace(/^#/, "")}"></span>`)
      .join("");
    const badge = theme.extracted ? "PPTX 추출" : (theme.layout?.coverDark ? "Dark Keynote" : "Editorial Light");

    card.innerHTML = `
      <div class="style-card-head">
        <span class="style-name">${theme.name}</span>
        <span class="style-tag">${badge}</span>
      </div>
      <div class="style-desc">${theme.description || ""}</div>
      <div class="swatches">${swatchesHtml}</div>
    `;
    card.addEventListener("click", () => {
      state.ir.theme = theme.id;
      $("irJsonEditor").value = JSON.stringify(state.ir, null, 2);
      renderStyleList();
      requestPreview();
      showToast(`스타일 적용: ${theme.name}`);
    });
    list.appendChild(card);
  }

  const activeTheme = state.themes.find((t) => t.id === activeId);
  $("activeStyleBadge").textContent = `Style: ${activeTheme?.name ?? activeId}`;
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
  $("fieldSubtitle").value = typeof slide.subtitle === "string" ? slide.subtitle : titleRunsToMarkup(slide.subtitle);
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
  const resp = await fetch("/api/preview", {
    method: "POST",
    headers: { "Content-Type": "application/json" },
    body: JSON.stringify({
      ir: state.ir,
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
  status.textContent = `"${file.name}" 스타일 추출 중...`;
  try {
    const buf = await file.arrayBuffer();
    const resp = await fetch("/api/import-style", {
      method: "POST",
      headers: {
        "Content-Type": "application/octet-stream",
        "X-Style-Name": encodeURIComponent(file.name),
      },
      body: buf,
    });
    const data = await resp.json();
    if (!resp.ok || !data.ok) {
      throw new Error(data.error ?? resp.statusText);
    }
    state.themes = data.themes;
    state.customThemesById.set(data.stylePack.id, data.stylePack);
    state.ir.theme = data.stylePack.id;
    renderStyleList();
    await requestPreview();
    status.textContent = `등록 완료: ${data.stylePack.name}`;
    showToast(`PPTX 스타일 추출 및 적용 완료: ${data.stylePack.name}`);
  } catch (err) {
    status.textContent = `추출 실패: ${err.message}`;
  }
}

async function handleExportPptx() {
  const btn = $("exportPptxBtn");
  btn.disabled = true;
  btn.textContent = "PPTX 생성 중...";
  try {
    const customTheme = state.customThemesById.get(state.ir.theme) ?? null;
    const resp = await fetch("/api/export", {
      method: "POST",
      headers: { "Content-Type": "application/json" },
      body: JSON.stringify({
        ir: state.ir,
        facts: state.facts,
        policy: state.policy,
        themeId: state.ir.theme,
        customTheme,
        strictPolicy: true,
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
    a.download = `${state.ir.theme || "fdai"}-keynote.pptx`;
    document.body.appendChild(a);
    a.click();
    a.remove();
    URL.revokeObjectURL(url);
    showToast("PPTX 파일이 생성되어 다운로드되었습니다.");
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
  bindSlideField("fieldSubtitle", (s, v) => { s.subtitle = v; });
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

  renderSlideList();
  renderStyleList();
  renderPolicySummary();
  syncEditorToActiveSlide();
  await requestPreview();
}

init().catch((err) => {
  showToast(`초기화 오류: ${err.message}`);
});
