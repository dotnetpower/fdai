// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

/* Settings > Integrations: Document OCR Performance Benchmark Modal & Compare Studio controller.
 * Non-persistent (`persisted: false`, `execution_authority: false`), bilingual via tUi(). */
(function initOcrBenchmarkModal() {
  "use strict";

  const openBtn = document.getElementById("slOcrBenchToggleBtn");
  const modal = document.getElementById("slOcrBenchModal");
  const dialog = document.getElementById("slOcrBenchDialog");
  const workbench = document.getElementById("slOcrBenchWorkbench");
  if (!openBtn || !modal || !dialog || !workbench) return;

  const isEn = () => String(document.documentElement.lang || "ko").toLowerCase().startsWith("en");
  const tUi = (ko, en) => (isEn() ? en : ko);

  const closeBtn = document.getElementById("slOcrBenchCloseBtn");
  const dismissBtn = document.getElementById("slOcrBenchDismissBtn");
  const stateBadge = document.getElementById("slOcrBenchStateBadge");
  const visionReadyPill = document.getElementById("slOcrVisionReadyPill");
  const visionReadyText = document.getElementById("slOcrVisionReadyText");
  const statusText = document.getElementById("slOcrBenchStatusText");
  const metaText = document.getElementById("slOcrBenchMetaText");

  const dropzone = document.getElementById("slOcrBenchDropzone");
  const fileInput = document.getElementById("slOcrBenchFileInput");
  const pickBtn = document.getElementById("slOcrBenchPickBtn");
  const runBtn = document.getElementById("slOcrBenchRunBtn");
  const fileNameEl = document.getElementById("slOcrBenchFileName");
  const fileHintEl = document.getElementById("slOcrBenchFileHint");
  const modeSel = document.getElementById("slOcrBenchMode");
  const langSel = document.getElementById("slOcrBenchLang");
  const dpiSel = document.getElementById("slOcrBenchDpi");
  const forceOcrChk = document.getElementById("slOcrBenchForceOcr");
  const visionTablesChk = document.getElementById("slOcrBenchVisionTables");

  const kpiLatency = document.getElementById("slOcrKpiLatency");
  const kpiPages = document.getElementById("slOcrKpiPages");
  const kpiChars = document.getElementById("slOcrKpiChars");
  const kpiTables = document.getElementById("slOcrKpiTables");

  const previewHeading = document.getElementById("slOcrPreviewHeading");
  const prevPageBtn = document.getElementById("slOcrPrevPageBtn");
  const nextPageBtn = document.getElementById("slOcrNextPageBtn");
  const pageIndicator = document.getElementById("slOcrPageIndicator");
  const zoomOutBtn = document.getElementById("slOcrZoomOutBtn");
  const zoomResetBtn = document.getElementById("slOcrZoomResetBtn");
  const zoomInBtn = document.getElementById("slOcrZoomInBtn");
  const overlayToggleBtn = document.getElementById("slOcrOverlayToggleBtn");
  const boxInspectText = document.getElementById("slOcrBoxInspectText");
  const stageViewport = document.getElementById("slOcrStageViewport");

  const tabTablesCnt = document.getElementById("slOcrTabTablesCnt");
  const tabReviewCnt = document.getElementById("slOcrTabReviewCnt");
  const copyMdBtn = document.getElementById("slOcrCopyMdBtn");
  const markdownOut = document.getElementById("slOcrMarkdownOut");
  const tablesOut = document.getElementById("slOcrTablesOut");
  const compareOut = document.getElementById("slOcrCompareOut");
  const reviewOut = document.getElementById("slOcrReviewOut");

  let selectedFile = null;
  let lastReport = null;
  let activePageIdx = 0;
  let showOverlays = true;
  let zoomPct = 100;
  let running = false;
  let samplesProbed = false;
  let prevBodyOverflow = "";

  function setBadge(tone, label) {
    if (!stateBadge) return;
    stateBadge.className = `cs-badge tone-${tone}`;
    stateBadge.replaceChildren();
    const dot = document.createElement("span");
    dot.className = "cs-dot";
    stateBadge.appendChild(dot);
    stateBadge.appendChild(document.createTextNode(label));
  }

  function setStatus(text, meta) {
    if (statusText) statusText.textContent = text;
    if (metaText && meta != null) metaText.textContent = meta;
  }

  async function probeVisionReadinessOnce() {
    if (samplesProbed) return;
    samplesProbed = true;
    try {
      const r = await fetch("/api/v1/settings/integrations/ocr-benchmark/samples", {
        headers: { Accept: "application/json" }
      });
      const j = await r.json().catch(() => null);
      const tv = j && j.table_vision;
      if (visionReadyPill && visionReadyText) {
        const ready = Boolean(tv && tv.detection_available && tv.structure_available);
        visionReadyPill.classList.toggle("is-ready", ready);
        visionReadyText.textContent = ready
          ? tUi("Table Transformer 준비됨", "Table Transformer Ready")
          : tUi("Table Transformer 미구성", "Table Transformer Offline");
      }
    } catch (_e) {
      if (visionReadyText) {
        visionReadyText.textContent = tUi("시각 모델 상태 미확인", "Vision Model Unchecked");
      }
    }
  }

  function openModal() {
    prevBodyOverflow = document.body.style.overflow;
    document.body.style.overflow = "hidden";
    modal.hidden = false;
    openBtn.setAttribute("aria-expanded", "true");
    probeVisionReadinessOnce();
    try {
      dialog.focus({ preventScroll: true });
    } catch (_e) { /* no-op */ }
  }

  function closeModal() {
    if (modal.hidden) return;
    modal.hidden = true;
    document.body.style.overflow = prevBodyOverflow;
    openBtn.setAttribute("aria-expanded", "false");
    try {
      openBtn.focus({ preventScroll: true });
    } catch (_e) { /* no-op */ }
  }

  openBtn.addEventListener("click", openModal);
  closeBtn?.addEventListener("click", closeModal);
  dismissBtn?.addEventListener("click", closeModal);
  modal.addEventListener("click", (ev) => {
    if (ev.target === modal) closeModal();
  });
  document.addEventListener("keydown", (ev) => {
    if (ev.key === "Escape" && !modal.hidden) {
      ev.preventDefault();
      ev.stopPropagation();
      closeModal();
    }
  });

  // Tab switching
  const tabButtons = Array.from(workbench.querySelectorAll("[data-ocr-tab]"));
  const tabPanes = Array.from(workbench.querySelectorAll("[data-ocr-tab-pane]"));
  function activateTab(tabId) {
    for (const btn of tabButtons) {
      const active = btn.getAttribute("data-ocr-tab") === tabId;
      btn.classList.toggle("is-active", active);
      btn.setAttribute("aria-selected", String(active));
    }
    for (const pane of tabPanes) {
      pane.hidden = pane.getAttribute("data-ocr-tab-pane") !== tabId;
    }
  }
  for (const btn of tabButtons) {
    btn.addEventListener("click", () => activateTab(btn.getAttribute("data-ocr-tab") || "markdown"));
  }

  // Copy Markdown button
  copyMdBtn?.addEventListener("click", async () => {
    const doc = primaryMeasuredResult(lastReport);
    const md = doc && doc.markdown ? doc.markdown : "";
    if (!md) return;
    try {
      await navigator.clipboard.writeText(md);
      const orig = copyMdBtn.textContent;
      copyMdBtn.textContent = tUi("복사됨", "Copied");
      setTimeout(() => {
        copyMdBtn.textContent = orig || tUi("Markdown 복사", "Copy Markdown");
      }, 1600);
    } catch (_e) { /* ignore */ }
  });

  // Built-in sample 1-click buttons
  const sampleBtns = Array.from(workbench.querySelectorAll("[data-ocr-sample]"));
  for (const btn of sampleBtns) {
    btn.addEventListener("click", () => {
      const sid = btn.getAttribute("data-ocr-sample");
      if (!sid || running) return;
      for (const b of sampleBtns) b.classList.toggle("is-active", b === btn);
      runBenchmark({ sample_id: sid });
    });
  }

  // File picker & drag-and-drop
  function acceptFile(file) {
    if (!file) return;
    if (file.size > 16 * 1024 * 1024) {
      setBadge("sre", tUi("용량 초과", "File Too Large"));
      setStatus(
        tUi("최대 16 MiB 이하의 PDF 또는 이미지 파일만 테스트할 수 있습니다.", "Only PDF or image files up to 16 MiB are supported."),
        null
      );
      return;
    }
    selectedFile = file;
    for (const b of sampleBtns) b.classList.remove("is-active");
    if (fileNameEl) fileNameEl.textContent = `${file.name} (${(file.size / 1024).toFixed(1)} KB)`;
    if (fileHintEl) {
      fileHintEl.textContent = tUi(
        "준비 완료 · '측정 실행'을 눌러 OCR·표 구조·오버레이를 실측하세요.",
        "Ready · Click 'Run' to benchmark OCR, table structure, and overlays."
      );
    }
    if (runBtn) runBtn.disabled = false;
  }

  pickBtn?.addEventListener("click", () => fileInput?.click());
  fileInput?.addEventListener("change", () => {
    const file = fileInput.files && fileInput.files[0];
    if (file) acceptFile(file);
  });

  if (dropzone) {
    dropzone.addEventListener("dragover", (e) => {
      e.preventDefault();
      dropzone.classList.add("is-dragover");
    });
    dropzone.addEventListener("dragleave", () => dropzone.classList.remove("is-dragover"));
    dropzone.addEventListener("drop", (e) => {
      e.preventDefault();
      dropzone.classList.remove("is-dragover");
      const file = e.dataTransfer && e.dataTransfer.files && e.dataTransfer.files[0];
      if (file) acceptFile(file);
    });
  }

  runBtn?.addEventListener("click", async () => {
    if (!selectedFile || running) return;
    try {
      const b64 = await readFileAsBase64(selectedFile);
      await runBenchmark({
        filename: selectedFile.name,
        media_type: selectedFile.type || "application/octet-stream",
        content_base64: b64
      });
    } catch (_err) {
      setBadge("sre", tUi("읽기 실패", "Read Failed"));
      setStatus(tUi("파일을 읽지 못했습니다. 다시 선택해 주세요.", "Failed to read the selected file."), null);
    }
  });

  function readFileAsBase64(file) {
    return new Promise((resolve, reject) => {
      const reader = new FileReader();
      reader.onload = () => {
        const res = String(reader.result || "");
        const idx = res.indexOf(";base64,");
        resolve(idx >= 0 ? res.slice(idx + 8) : res);
      };
      reader.onerror = () => reject(new Error("file_read_error"));
      reader.readAsDataURL(file);
    });
  }

  async function runBenchmark(sourcePayload) {
    if (running) return;
    running = true;
    const visionOn = Boolean(visionTablesChk?.checked);
    setBadge("sre", visionOn ? tUi("시각 표 추론 중...", "Vision Running...") : tUi("측정 중...", "Running..."));
    setStatus(
      visionOn
        ? tUi("문서 OCR 및 Table Transformer 시각 표 모델을 실행하고 있습니다...", "Running OCR and Table Transformer visual table model...")
        : tUi("문서 추출 및 성능 지표를 실측하고 있습니다...", "Measuring document extraction and OCR performance..."),
      tUi("격리 실행 중 · 저장 안 함", "Isolated execution · Not persisted")
    );
    for (const b of sampleBtns) b.disabled = true;
    if (runBtn) runBtn.disabled = true;
    if (copyMdBtn) copyMdBtn.disabled = true;

    const payload = Object.assign({}, sourcePayload, {
      mode: modeSel?.value || "compare",
      languages: langSel?.value || "kor+eng",
      pdf_dpi: Number(dpiSel?.value || 200),
      max_pages: 10,
      force_ocr: Boolean(forceOcrChk?.checked),
      use_visual_table_model: visionOn
    });

    try {
      const resp = await fetch("/api/v1/settings/integrations/ocr-benchmark", {
        method: "POST",
        headers: { "Content-Type": "application/json", Accept: "application/json" },
        body: JSON.stringify(payload)
      });
      const json = await resp.json().catch(() => null);
      if (!resp.ok || !json || !json.report) {
        const msg = json?.message || `HTTP ${resp.status}`;
        setBadge("sre", tUi("측정 실패", "Failed"));
        setStatus(tUi(`OCR 성능 측정 실패: ${msg}`, `OCR benchmark failed: ${msg}`), null);
        return;
      }
      lastReport = json.report;
      activePageIdx = 0;
      zoomPct = 100;
      updateZoomLabel();
      renderReport(lastReport);
    } catch (err) {
      setBadge("sre", tUi("연결 오류", "Network Error"));
      setStatus(
        tUi("OCR 벤치마크 API 연결에 실패했습니다.", "Failed to reach the OCR benchmark API."),
        String(err?.message || "")
      );
    } finally {
      running = false;
      for (const b of sampleBtns) b.disabled = false;
      if (runBtn) runBtn.disabled = !selectedFile;
    }
  }

  function primaryMeasuredResult(report) {
    if (!report || !Array.isArray(report.providers)) return null;
    const hit = report.providers.find((p) => p && p.result);
    return hit ? hit.result : null;
  }

  function renderReport(report) {
    const doc = primaryMeasuredResult(report);
    const providers = Array.isArray(report.providers) ? report.providers : [];
    const localProv = providers.find((p) => p.provider === "local_rust");

    if (doc && doc.metrics) {
      const m = doc.metrics;
      setBadge("live", tUi("실측 완료", "Measured"));
      setStatus(
        tUi(
          `${report.filename} 실측 완료 · 엔진 ${doc.engine} (${(report.payload_bytes / 1024).toFixed(1)} KB)`,
          `Measured ${report.filename} · Engine ${doc.engine} (${(report.payload_bytes / 1024).toFixed(1)} KB)`
        ),
        `dpi=${report.pdf_dpi} · lang=${report.languages}${report.table_vision_used ? " · vision=on" : ""}`
      );
      if (kpiLatency) kpiLatency.textContent = `${m.total_elapsed_ms} ms (${m.per_page_ms} ms/p)`;
      if (kpiPages) {
        kpiPages.textContent = tUi(
          `${m.pages_processed}p · 네이티브 ${m.native_pages} / OCR ${m.ocr_fallback_pages}`,
          `${m.pages_processed}p · Native ${m.native_pages} / OCR ${m.ocr_fallback_pages}`
        );
      }
      if (kpiChars) {
        const koPct = Math.round((m.hangul_ratio || 0) * 100);
        const enPct = Math.round((m.latin_ratio || 0) * 100);
        kpiChars.textContent = tUi(
          `${m.line_count}줄 · ${m.char_count}자 (한 ${koPct}% / 영 ${enPct}%)`,
          `${m.line_count} lines · ${m.char_count} chars (KO ${koPct}% / EN ${enPct}%)`
        );
      }
      if (kpiTables) {
        kpiTables.textContent = tUi(
          `표 ${m.table_count}개 · 검토 ${m.review_flag_count}건`,
          `${m.table_count} tables · ${m.review_flag_count} review`
        );
      }
      if (tabTablesCnt) tabTablesCnt.textContent = String(m.table_count || 0);
      if (tabReviewCnt) tabReviewCnt.textContent = String(m.review_flag_count || 0);
      const hasMd = Boolean(doc.markdown && doc.markdown.trim());
      if (copyMdBtn) copyMdBtn.disabled = !hasMd;
      if (markdownOut) {
        markdownOut.textContent = hasMd
          ? doc.markdown
          : tUi("(추출된 텍스트가 없습니다)", "(No text extracted)");
      }
      if (boxInspectText) {
        boxInspectText.textContent = tUi(
          "영역을 클릭하면 인식 내용과 신뢰도를 표시합니다.",
          "Click any overlay box to inspect recognized text and confidence."
        );
      }
      renderTables(doc.tables || []);
      renderReviewFlags(doc.review_flags || []);
      renderPagePreview(doc, activePageIdx);
    } else {
      setBadge("neutral", tUi("미측정", "Not Measured"));
      const reason = (localProv && localProv.reason) || (providers[0] && providers[0].reason) || "";
      setStatus(reason || tUi("선택한 공급자가 아직 구성되지 않았습니다.", "Selected provider is not configured."), null);
      if (kpiLatency) kpiLatency.textContent = tUi("미측정", "Not measured");
      if (kpiPages) kpiPages.textContent = tUi("미측정", "Not measured");
      if (kpiChars) kpiChars.textContent = tUi("미측정", "Not measured");
      if (kpiTables) kpiTables.textContent = tUi("미측정", "Not measured");
      if (copyMdBtn) copyMdBtn.disabled = true;
      if (markdownOut) markdownOut.textContent = reason || tUi("추출 결과가 없습니다.", "No extraction result.");
      renderTables([]);
      renderReviewFlags([]);
      if (stageViewport) {
        stageViewport.replaceChildren();
        const empty = document.createElement("div");
        empty.className = "ocr-empty-stage";
        const p = document.createElement("p");
        p.textContent = reason || tUi("표시할 페이지가 없습니다.", "No page preview available.");
        empty.appendChild(p);
        stageViewport.appendChild(empty);
      }
      activateTab("compare");
    }

    renderProviderCompare(providers);
  }

  function updateZoomLabel() {
    if (zoomResetBtn) zoomResetBtn.textContent = `${zoomPct}%`;
    const canvas = stageViewport?.querySelector(".ocr-page-canvas");
    if (canvas) {
      const basePx = 540;
      canvas.style.width = `${Math.round((basePx * zoomPct) / 100)}px`;
    }
  }

  zoomOutBtn?.addEventListener("click", () => {
    zoomPct = Math.max(60, zoomPct - 20);
    updateZoomLabel();
  });
  zoomInBtn?.addEventListener("click", () => {
    zoomPct = Math.min(200, zoomPct + 20);
    updateZoomLabel();
  });
  zoomResetBtn?.addEventListener("click", () => {
    zoomPct = 100;
    updateZoomLabel();
  });

  function renderPagePreview(doc, pageIndex) {
    if (!stageViewport) return;
    const pages = Array.isArray(doc.pages) ? doc.pages : [];
    const total = pages.length;
    if (total === 0) {
      if (pageIndicator) pageIndicator.textContent = "0 / 0";
      if (prevPageBtn) prevPageBtn.disabled = true;
      if (nextPageBtn) nextPageBtn.disabled = true;
      return;
    }
    const idx = Math.max(0, Math.min(pageIndex, total - 1));
    activePageIdx = idx;
    const page = pages[idx];
    if (pageIndicator) pageIndicator.textContent = `${idx + 1} / ${total}`;
    if (prevPageBtn) prevPageBtn.disabled = idx <= 0;
    if (nextPageBtn) nextPageBtn.disabled = idx >= total - 1;
    if (previewHeading) {
      const routeLabel = page.route === "native_text"
        ? tUi("네이티브 추출", "Native")
        : page.route === "ocr_fallback"
          ? tUi("로컬 OCR", "Local OCR")
          : String(page.route || "");
      previewHeading.textContent = tUi(
        `원본 페이지 · ${page.page_number}p (${routeLabel}, ${page.column_count}단)`,
        `Source Page · p.${page.page_number} (${routeLabel}, ${page.column_count}-col)`
      );
    }

    stageViewport.replaceChildren();
    const canvas = document.createElement("div");
    canvas.className = "ocr-page-canvas";
    const pw = Math.max(100, Number(page.width || 612));
    const ph = Math.max(100, Number(page.height || 792));
    canvas.style.width = `${Math.round((540 * zoomPct) / 100)}px`;
    canvas.style.maxWidth = zoomPct <= 100 ? "100%" : "none";
    canvas.style.aspectRatio = `${pw} / ${ph}`;

    if (page.preview_data_url) {
      const img = document.createElement("img");
      img.src = page.preview_data_url;
      img.alt = tUi(`문서 ${page.page_number}페이지 원본 미리보기`, `Document page ${page.page_number} preview`);
      canvas.appendChild(img);
    } else {
      const svgNS = "http://www.w3.org/2000/svg";
      const svg = document.createElementNS(svgNS, "svg");
      svg.setAttribute("viewBox", `0 0 ${pw} ${ph}`);
      svg.style.width = "100%";
      svg.style.height = "100%";
      svg.style.display = "block";
      const blocks = Array.isArray(page.blocks) ? page.blocks : [];
      for (const blk of blocks.slice(0, 60)) {
        const b = blk.bbox || {};
        const tx = Math.round((b.norm_x0 || 0.05) * pw);
        const ty = Math.round(((b.norm_y0 || 0.05) + Math.max(0.015, ((b.norm_y1 || 0.08) - (b.norm_y0 || 0.05)) * 0.78)) * ph);
        const textEl = document.createElementNS(svgNS, "text");
        textEl.setAttribute("x", String(tx));
        textEl.setAttribute("y", String(ty));
        textEl.setAttribute("font-size", blk.kind === "heading" ? "13" : "9.5");
        textEl.setAttribute("fill", "#0f172a");
        textEl.textContent = String(blk.text || "").slice(0, 88);
        svg.appendChild(textEl);
      }
      canvas.appendChild(svg);
    }

    if (showOverlays) {
      const layer = document.createElement("div");
      layer.className = "ocr-bbox-layer";
      const focusBox = (el, label) => {
        layer.querySelectorAll(".ocr-bbox-box.is-focused").forEach((n) => n.classList.remove("is-focused"));
        el.classList.add("is-focused");
        if (boxInspectText) boxInspectText.textContent = label;
      };
      const blocks = Array.isArray(page.blocks) ? page.blocks : [];
      for (const blk of blocks.slice(0, 80)) {
        const b = blk.bbox;
        if (!b) continue;
        const box = document.createElement("div");
        box.className = `ocr-bbox-box${blk.source_route === "ocr_fallback" ? " is-ocr" : ""}`;
        box.style.left = `${(b.norm_x0 * 100).toFixed(2)}%`;
        box.style.top = `${(b.norm_y0 * 100).toFixed(2)}%`;
        box.style.width = `${Math.max(1.8, (b.norm_x1 - b.norm_x0) * 100).toFixed(2)}%`;
        box.style.height = `${Math.max(1.5, (b.norm_y1 - b.norm_y0) * 100).toFixed(2)}%`;
        const confPct = Math.round((blk.confidence || 0) * 100);
        const label = `[${blk.kind} · ${confPct}%] ${blk.text}`;
        box.title = label;
        box.addEventListener("click", () => focusBox(box, label));
        layer.appendChild(box);
      }
      const pageTables = (doc.tables || []).filter((t) => t.page === page.page_number);
      for (const tbl of pageTables) {
        const b = tbl.bbox;
        if (!b) continue;
        const box = document.createElement("div");
        box.className = "ocr-bbox-box is-table";
        box.style.left = `${(b.norm_x0 * 100).toFixed(2)}%`;
        box.style.top = `${(b.norm_y0 * 100).toFixed(2)}%`;
        box.style.width = `${Math.max(4, (b.norm_x1 - b.norm_x0) * 100).toFixed(2)}%`;
        box.style.height = `${Math.max(4, (b.norm_y1 - b.norm_y0) * 100).toFixed(2)}%`;
        const label = tUi(
          `표 ${tbl.id} (${tbl.row_count}×${tbl.column_count} · 신뢰도 ${Math.round((tbl.confidence || 0) * 100)}%)`,
          `Table ${tbl.id} (${tbl.row_count}×${tbl.column_count} · conf ${Math.round((tbl.confidence || 0) * 100)}%)`
        );
        box.title = label;
        box.addEventListener("click", () => {
          focusBox(box, label);
          activateTab("tables");
        });
        layer.appendChild(box);
      }
      canvas.appendChild(layer);
    }

    stageViewport.appendChild(canvas);
  }

  prevPageBtn?.addEventListener("click", () => {
    const doc = primaryMeasuredResult(lastReport);
    if (doc && activePageIdx > 0) renderPagePreview(doc, activePageIdx - 1);
  });
  nextPageBtn?.addEventListener("click", () => {
    const doc = primaryMeasuredResult(lastReport);
    if (doc && activePageIdx + 1 < (doc.pages || []).length) renderPagePreview(doc, activePageIdx + 1);
  });
  overlayToggleBtn?.addEventListener("click", () => {
    showOverlays = !showOverlays;
    overlayToggleBtn.setAttribute("aria-pressed", String(showOverlays));
    const doc = primaryMeasuredResult(lastReport);
    if (doc) renderPagePreview(doc, activePageIdx);
  });

  function renderTables(tables) {
    if (!tablesOut) return;
    tablesOut.replaceChildren();
    if (!tables.length) {
      const p = document.createElement("p");
      p.className = "ocr-bench-sub";
      p.textContent = tUi("감지된 구조화 표가 없습니다.", "No structured tables detected.");
      tablesOut.appendChild(p);
      return;
    }
    for (const tbl of tables) {
      const wrap = document.createElement("div");
      wrap.className = "ocr-provider-card";
      const head = document.createElement("div");
      head.className = "ocr-provider-card-head";
      const strong = document.createElement("strong");
      strong.textContent = tUi(
        `${tbl.id} · ${tbl.row_count}행 × ${tbl.column_count}열 (p.${tbl.page})`,
        `${tbl.id} · ${tbl.row_count}×${tbl.column_count} (p.${tbl.page})`
      );
      const badge = document.createElement("span");
      badge.className = `cs-badge tone-${tbl.needs_review ? "sre" : "live"}`;
      badge.textContent = tUi(
        `신뢰도 ${Math.round((tbl.confidence || 0) * 100)}% · 채움률 ${Math.round((tbl.fill_ratio || 0) * 100)}%`,
        `Conf ${Math.round((tbl.confidence || 0) * 100)}% · Fill ${Math.round((tbl.fill_ratio || 0) * 100)}%`
      );
      head.appendChild(strong);
      head.appendChild(badge);
      wrap.appendChild(head);

      const grid = Array.from({ length: tbl.row_count }, () => Array(tbl.column_count).fill(null));
      for (const c of tbl.cells || []) {
        if (grid[c.row_index] && c.column_index < tbl.column_count) {
          grid[c.row_index][c.column_index] = c;
        }
      }
      const tableEl = document.createElement("table");
      tableEl.className = "ocr-extracted-table";
      grid.forEach((row, ri) => {
        const tr = document.createElement("tr");
        row.forEach((cellObj) => {
          const isHdr = ri === 0 || Boolean(cellObj && cellObj.is_header);
          const cell = document.createElement(isHdr ? "th" : "td");
          const txt = cellObj ? (cellObj.text || "") : "";
          cell.textContent = txt;
          if (!isHdr && cellObj && ["number", "percent", "count_percent"].includes(cellObj.cell_type)) {
            cell.className = "is-num";
          }
          tr.appendChild(cell);
        });
        tableEl.appendChild(tr);
      });
      wrap.appendChild(tableEl);
      tablesOut.appendChild(wrap);
    }
  }

  function renderProviderCompare(providers) {
    if (!compareOut) return;
    compareOut.replaceChildren();
    if (!providers.length) {
      const p = document.createElement("p");
      p.className = "ocr-bench-sub";
      p.textContent = tUi("비교할 공급자 결과가 없습니다.", "No provider comparison results.");
      compareOut.appendChild(p);
      return;
    }
    for (const entry of providers) {
      const card = document.createElement("div");
      card.className = "ocr-provider-card";
      const top = document.createElement("div");
      top.className = "ocr-provider-card-head";

      const title = document.createElement("strong");
      title.textContent = entry.provider === "local_rust"
        ? tUi("로컬 Rust 하이브리드 OCR (외부 전송 없음)", "Local Rust Hybrid OCR (No External Transfer)")
        : "Azure Document Intelligence";
      const tone = entry.status === "measured" ? "live" : entry.status === "failed" ? "sre" : "neutral";
      const badge = document.createElement("span");
      badge.className = `cs-badge tone-${tone}`;
      const dot = document.createElement("span");
      dot.className = "cs-dot";
      badge.appendChild(dot);
      badge.appendChild(document.createTextNode(
        entry.status === "measured"
          ? tUi("실측 완료", "Measured")
          : entry.status === "not_configured"
            ? tUi("미구성 (0 대체 없음)", "Not Configured")
            : entry.status === "requires_live_approval"
              ? tUi("승인 필요", "Approval Required")
              : entry.status
      ));
      top.appendChild(title);
      top.appendChild(badge);
      card.appendChild(top);

      if (entry.result && entry.result.metrics) {
        const m = entry.result.metrics;
        const confPct = Math.round((m.avg_confidence || 0) * 100);
        const engineRow = document.createElement("div");
        engineRow.className = "ocr-bench-sub";
        engineRow.textContent = tUi(`엔진: ${entry.engine}`, `Engine: ${entry.engine}`);
        card.appendChild(engineRow);

        const metricsGrid = document.createElement("div");
        metricsGrid.className = "ocr-provider-metrics";
        const pairs = [
          [tUi("소요 시간", "Latency"), `${m.total_elapsed_ms} ms`],
          [tUi("추출량", "Extracted"), tUi(`${m.line_count}줄 · ${m.char_count}자`, `${m.line_count}L · ${m.char_count}C`)],
          [tUi("표 · 평균 신뢰도", "Tables · Conf"), tUi(`표 ${m.table_count}개 · ${confPct}%`, `${m.table_count} tbl · ${confPct}%`)]
        ];
        for (const [k, v] of pairs) {
          const stat = document.createElement("div");
          stat.className = "ocr-provider-stat";
          const sk = document.createElement("span");
          sk.textContent = k;
          const sv = document.createElement("strong");
          sv.textContent = v;
          stat.appendChild(sk);
          stat.appendChild(sv);
          metricsGrid.appendChild(stat);
        }
        card.appendChild(metricsGrid);

        const bar = document.createElement("div");
        bar.className = "ocr-conf-bar";
        const fill = document.createElement("span");
        fill.style.width = `${Math.max(4, Math.min(100, confPct))}%`;
        bar.appendChild(fill);
        card.appendChild(bar);
      } else {
        const detail = document.createElement("div");
        detail.className = "ocr-bench-sub";
        detail.textContent = entry.reason || tUi("미측정 상태", "Not measured");
        card.appendChild(detail);
      }
      compareOut.appendChild(card);
    }
  }

  function renderReviewFlags(flags) {
    if (!reviewOut) return;
    reviewOut.replaceChildren();
    if (!flags.length) {
      const card = document.createElement("div");
      card.className = "ocr-review-item";
      const head = document.createElement("div");
      head.className = "ocr-provider-card-head";
      const title = document.createElement("strong");
      title.textContent = tUi("검토가 필요한 이상 징후 없음", "No Review Flags Detected");
      const badge = document.createElement("span");
      badge.className = "cs-badge tone-live";
      badge.textContent = tUi("침묵 실패 0건", "0 Silent Failures");
      head.appendChild(title);
      head.appendChild(badge);
      const sub = document.createElement("div");
      sub.className = "ocr-bench-sub";
      sub.textContent = tUi(
        "모든 페이지와 표 구조가 신뢰도 기준을 충족했습니다.",
        "All pages and detected tables passed confidence checks."
      );
      card.appendChild(head);
      card.appendChild(sub);
      reviewOut.appendChild(card);
      return;
    }
    for (const flag of flags) {
      const item = document.createElement("div");
      item.className = "ocr-review-item";
      const top = document.createElement("div");
      top.className = "ocr-provider-card-head";
      const codeEl = document.createElement("strong");
      codeEl.textContent = `p.${flag.page} · ${flag.code}`;
      const sev = document.createElement("span");
      sev.className = `cs-badge tone-${flag.severity === "high" ? "sre" : "neutral"}`;
      sev.textContent = flag.severity;
      top.appendChild(codeEl);
      top.appendChild(sev);
      const msg = document.createElement("div");
      msg.className = "ocr-bench-sub";
      msg.textContent = flag.message;
      item.appendChild(top);
      item.appendChild(msg);
      reviewOut.appendChild(item);
    }
  }
})();
