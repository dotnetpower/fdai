/** Pro Modals wiring all extended Studio Assets, AI Authoring, QA/Comments, and Multi-Format I/O APIs (GAP-05). */
import { api } from "./api.js";
import { escapeHtml, showToast, state } from "./state.js";
import { pushUndoSnapshot } from "./undo.js";

function downloadTextFile(filename, content, mime = "text/plain;charset=utf-8") {
  const blob = new Blob([content], { type: mime });
  const url = URL.createObjectURL(blob);
  const a = document.createElement("a");
  a.href = url;
  a.download = filename;
  a.click();
  URL.revokeObjectURL(url);
}

function addCustomElementToActiveSlide(elSpec) {
  const slide = state.ir?.slides?.[state.activeSlideIndex];
  if (!slide) { showToast("활성 슬라이드가 없습니다."); return; }
  pushUndoSnapshot();
  slide.customElements = Array.isArray(slide.customElements) ? slide.customElements : [];
  slide.customElements.push({ id: `pro-${Date.now().toString(36)}`, ...elSpec });
  window.dispatchEvent(new CustomEvent("fdai:deck-mutated", { detail: { forceSync: true, rerenderStage: true } }));
}

function createModalShell(id, title, bodyHtml) {
  document.getElementById(id)?.remove();
  const backdrop = document.createElement("div");
  backdrop.id = id;
  backdrop.style.cssText = "position:fixed;inset:0;z-index:9620;background:rgba(2,6,23,0.68);display:flex;align-items:center;justify-content:center;padding:20px;";
  // fdai-ignore: fdai.js.inner-html reason=bodyHtml is a fixed template in this file
  backdrop.innerHTML = `<div style="width:min(680px,95vw);max-height:86vh;overflow:auto;background:#0F172A;color:#F8FAFC;border:1px solid #334155;border-radius:14px;padding:20px;box-shadow:0 24px 64px rgba(0,0,0,0.45);font-family:Pretendard,sans-serif;">
    <div style="display:flex;justify-content:space-between;align-items:center;margin-bottom:14px;">
      <strong style="font-size:16px;">${escapeHtml(title)}</strong>
      <button type="button" data-close-pro-modal style="background:transparent;color:#94A3B8;border:0;font-size:18px;cursor:pointer;">✕</button>
    </div>
    ${bodyHtml}
  </div>`;
  document.body.appendChild(backdrop);
  backdrop.querySelector("[data-close-pro-modal]")?.addEventListener("click", () => backdrop.remove());
  backdrop.addEventListener("click", (e) => { if (e.target === backdrop) backdrop.remove(); });
  return backdrop;
}

export function openInsertProModal(defaultTab = "table") {
  const modal = createModalShell("psInsertProModal", "프로 요소 삽입 (네이티브 표 · 다이어그램 DSL · 아이콘 · QR · 수식)", `
    <div style="display:grid;grid-template-columns:1fr 1fr;gap:12px;">
      <section style="background:#1E293B;border:1px solid #334155;border-radius:10px;padding:12px;">
        <div style="font-size:13px;font-weight:700;margin-bottom:8px;">네이티브 PowerPoint 표</div>
        <textarea id="proTableCsv" rows="3" style="width:100%;box-sizing:border-box;background:#0F172A;color:#F8FAFC;border:1px solid #334155;border-radius:6px;padding:6px;font-size:12px;">항목,기존,FDAI\n탐지 속도,수동 점검,실시간 14초\n검증 방식,사후 확인,독립 상태 검증</textarea>
        <button type="button" id="proAddTableBtn" style="margin-top:8px;padding:7px 12px;border-radius:8px;border:0;background:#2563EB;color:#fff;cursor:pointer;font-size:12px;">네이티브 표 삽입</button>
      </section>
      <section style="background:#1E293B;border:1px solid #334155;border-radius:10px;padding:12px;">
        <div style="font-size:13px;font-weight:700;margin-bottom:8px;">다이어그램 DSL (Mermaid / D2)</div>
        <textarea id="proDslText" rows="3" style="width:100%;box-sizing:border-box;background:#0F172A;color:#F8FAFC;border:1px solid #334155;border-radius:6px;padding:6px;font-size:12px;">graph LR\nA[Telemetry] --> B[Policy Engine]\nB --> C[Verified Action]</textarea>
        <button type="button" id="proAddDslBtn" style="margin-top:8px;padding:7px 12px;border-radius:8px;border:0;background:#2563EB;color:#fff;cursor:pointer;font-size:12px;">네이티브 다이어그램 삽입</button>
      </section>
      <section style="background:#1E293B;border:1px solid #334155;border-radius:10px;padding:12px;">
        <div style="font-size:13px;font-weight:700;margin-bottom:8px;">QR 코드 · LaTeX 수식</div>
        <input id="proQrInput" type="text" value="https://msfdai.com" style="width:100%;box-sizing:border-box;background:#0F172A;color:#F8FAFC;border:1px solid #334155;border-radius:6px;padding:6px;font-size:12px;margin-bottom:6px;"/>
        <button type="button" id="proAddQrBtn" style="padding:6px 10px;border-radius:8px;border:0;background:#0EA5E9;color:#fff;cursor:pointer;font-size:12px;margin-right:6px;">QR 삽입</button>
        <input id="proMathInput" type="text" value="\\frac{MTTR_{after}}{MTTR_{before}} \\le 0.25" style="width:100%;box-sizing:border-box;background:#0F172A;color:#F8FAFC;border:1px solid #334155;border-radius:6px;padding:6px;font-size:12px;margin:8px 0 6px;"/>
        <button type="button" id="proAddMathBtn" style="padding:6px 10px;border-radius:8px;border:0;background:#8B5CF6;color:#fff;cursor:pointer;font-size:12px;">수식 삽입</button>
      </section>
      <section style="background:#1E293B;border:1px solid #334155;border-radius:10px;padding:12px;">
        <div style="font-size:13px;font-weight:700;margin-bottom:8px;">아이콘 팩 검색 (Azure/K8s/Fluent/CNCF)</div>
        <div style="display:flex;gap:6px;margin-bottom:8px;">
          <input id="proIconQuery" type="text" value="azure" placeholder="검색어..." style="flex:1;background:#0F172A;color:#F8FAFC;border:1px solid #334155;border-radius:6px;padding:6px;font-size:12px;"/>
          <button type="button" id="proIconSearchBtn" style="padding:6px 10px;border-radius:6px;border:1px solid #334155;background:#0F172A;color:#F8FAFC;cursor:pointer;font-size:12px;">검색</button>
        </div>
        <div id="proIconResults" style="display:flex;flex-wrap:wrap;gap:6px;max-height:110px;overflow:auto;"></div>
      </section>
    </div>
  `);

  modal.querySelector("#proAddTableBtn")?.addEventListener("click", () => {
    const lines = (modal.querySelector("#proTableCsv")?.value || "").split(/\r?\n/).filter(Boolean);
    const parsed = lines.map((l) => l.split(",").map((c) => c.trim()));
    const cols = (parsed[0] ?? ["Col 1", "Col 2"]).map((label) => ({ label }));
    const rows = parsed.slice(1);
    addCustomElementToActiveSlide({ kind: "table", name: "Native Table", x: 0.9, y: 2.1, w: 11.5, h: 3.8, columns: cols, rows });
    modal.remove();
    showToast("네이티브 PowerPoint 표를 삽입했습니다.");
  });

  modal.querySelector("#proAddDslBtn")?.addEventListener("click", () => {
    const dsl = modal.querySelector("#proDslText")?.value || "";
    addCustomElementToActiveSlide({ kind: "diagram", name: "DSL Diagram", x: 0.9, y: 2.0, w: 11.5, h: 4.2, dsl });
    modal.remove();
    showToast("네이티브 다이어그램을 삽입했습니다.");
  });

  modal.querySelector("#proAddQrBtn")?.addEventListener("click", () => {
    const url = modal.querySelector("#proQrInput")?.value || "https://msfdai.com";
    addCustomElementToActiveSlide({ kind: "qr", name: "QR Code", x: 10.8, y: 5.1, w: 1.6, h: 1.6, text: url });
    modal.remove();
    showToast("벡터 QR 코드를 삽입했습니다.");
  });

  modal.querySelector("#proAddMathBtn")?.addEventListener("click", () => {
    const latex = modal.querySelector("#proMathInput")?.value || "E = mc^2";
    addCustomElementToActiveSlide({ kind: "math", name: "Math Formula", x: 3.5, y: 5.2, w: 5.5, h: 1.1, latex });
    modal.remove();
    showToast("LaTeX 수식을 삽입했습니다.");
  });

  const runIconSearch = async () => {
    const q = modal.querySelector("#proIconQuery")?.value || "";
    const listEl = modal.querySelector("#proIconResults");
    if (!listEl) return;
    try {
      const res = await api.searchIcons(q, "all");
      const iconItems = Array.isArray(res.items) ? res.items : (res.icons ?? []);
      listEl.innerHTML = iconItems.slice(0, 12).map((ic) =>
        `<button type="button" data-pick-icon="${escapeHtml(ic.id)}" style="padding:5px 8px;border-radius:6px;border:1px solid #334155;background:#0F172A;color:#E2E8F0;font-size:11px;cursor:pointer;">${escapeHtml(ic.label)}</button>`
      ).join("") || "<span style='font-size:11px;color:#94A3B8;'>검색 결과 없음</span>";
      listEl.querySelectorAll("[data-pick-icon]").forEach((btn) => {
        btn.addEventListener("click", () => {
          const iconId = btn.getAttribute("data-pick-icon");
          addCustomElementToActiveSlide({ kind: "icon", name: `Icon ${iconId}`, x: 1.2, y: 2.2, w: 1.2, h: 1.2, iconId });
          modal.remove();
          showToast(`아이콘(${iconId})을 삽입했습니다.`);
        });
      });
    } catch { /* ignore */ }
  };
  modal.querySelector("#proIconSearchBtn")?.addEventListener("click", runIconSearch);
  runIconSearch();
  if (defaultTab === "table") modal.querySelector("#proTableCsv")?.focus();
}

export function openAiProModal() {
  const modal = createModalShell("psAiProModal", "✦ AI 코파일럿 프로 도구 (문서→덱 · 리뷰 · 대본 · Q&A · 다국어 번역)", `
    <div style="display:flex;flex-direction:column;gap:12px;">
      <section style="background:#1E293B;border:1px solid #334155;border-radius:10px;padding:12px;">
        <div style="font-size:13px;font-weight:700;margin-bottom:6px;">문서 / Markdown → 멀티 아키타입 전체 덱 생성</div>
        <textarea id="aiDocSource" rows="3" placeholder="# 제목\n- 핵심 수치 99.95%\n## 아키텍처..." style="width:100%;box-sizing:border-box;background:#0F172A;color:#F8FAFC;border:1px solid #334155;border-radius:6px;padding:8px;font-size:12px;"></textarea>
        <div style="display:flex;gap:8px;margin-top:8px;align-items:center;">
          <select id="aiPersonaSelect" style="background:#0F172A;color:#F8FAFC;border:1px solid #334155;border-radius:6px;padding:6px;font-size:12px;">
            <option value="cio">CIO / IT 임원</option>
            <option value="security-auditor">보안·컴플라이언스 감사관</option>
            <option value="developer-meetup">개발자 / SRE 밋업</option>
            <option value="board-executive">이사회 보고</option>
          </select>
          <button type="button" id="aiGenDeckBtn" style="padding:7px 12px;border-radius:8px;border:0;background:#2563EB;color:#fff;cursor:pointer;font-size:12px;">전체 덱 생성 적용</button>
        </div>
      </section>
      <div style="display:flex;flex-wrap:wrap;gap:8px;">
        <button type="button" id="aiStorylineBtn" style="padding:8px 12px;border-radius:8px;border:1px solid #334155;background:#1E293B;color:#F8FAFC;cursor:pointer;font-size:12px;">스토리라인 리뷰</button>
        <button type="button" id="aiVisualDebugBtn" style="padding:8px 12px;border-radius:8px;border:1px solid #334155;background:#1E293B;color:#F8FAFC;cursor:pointer;font-size:12px;">현재 슬라이드 비주얼 디버그</button>
        <button type="button" id="aiScriptBtn" style="padding:8px 12px;border-radius:8px;border:1px solid #334155;background:#1E293B;color:#F8FAFC;cursor:pointer;font-size:12px;">발표 대본·시간 자동 배분</button>
        <button type="button" id="aiQaAppendBtn" style="padding:8px 12px;border-radius:8px;border:1px solid #334155;background:#1E293B;color:#F8FAFC;cursor:pointer;font-size:12px;">Q&A + Appendix 슬라이드 추가</button>
        <button type="button" id="aiTranslateEnBtn" style="padding:8px 12px;border-radius:8px;border:1px solid #334155;background:#1E293B;color:#F8FAFC;cursor:pointer;font-size:12px;">EN 번역 Auto-Fit</button>
        <button type="button" id="aiTranslateKoBtn" style="padding:8px 12px;border-radius:8px;border:1px solid #334155;background:#1E293B;color:#F8FAFC;cursor:pointer;font-size:12px;">KO 번역 Auto-Fit</button>
      </div>
      <pre id="aiProOutput" style="margin:0;background:#020617;border:1px solid #1E293B;border-radius:8px;padding:10px;font-size:12px;color:#CBD5E1;max-height:200px;overflow:auto;white-space:pre-wrap;">도구를 실행하면 결과가 여기에 표시됩니다.</pre>
    </div>
  `);
  const out = modal.querySelector("#aiProOutput");

  modal.querySelector("#aiGenDeckBtn")?.addEventListener("click", async () => {
    const source = modal.querySelector("#aiDocSource")?.value || "# FDAI Autonomous Cloud Ops\n- 52 subscriptions monitored continuously";
    const persona = modal.querySelector("#aiPersonaSelect")?.value || "cio";
    const res = await api.aiGenerateDeck({ source, persona });
    if (res.ir) {
      pushUndoSnapshot();
      state.ir = { ...state.ir, ...res.ir, theme: state.ir?.theme ?? "copilot-luminous" };
      state.activeSlideIndex = 0;
      window.dispatchEvent(new CustomEvent("fdai:deck-mutated", { detail: { forceSync: true, rerenderStage: true } }));
      out.textContent = `총 ${res.ir.slides.length}장 멀티 아키타입 덱이 생성·적용되었습니다.`;
    }
  });

  modal.querySelector("#aiStorylineBtn")?.addEventListener("click", async () => {
    const res = await api.aiReviewStoryline({ ir: state.ir });
    out.textContent = `스토리라인 점수: ${res.score}/100 (슬라이드 ${res.slideCount}장)\n` + (res.findings ?? []).map((f) => `- [Slide ${f.slideIndex + 1}] ${f.message}`).join("\n");
  });

  modal.querySelector("#aiVisualDebugBtn")?.addEventListener("click", async () => {
    const slide = state.ir?.slides?.[state.activeSlideIndex] ?? {};
    const res = await api.aiVisualDebug({ slide, slideIndex: state.activeSlideIndex });
    out.textContent = res.issues?.length ? res.issues.map((i) => `- [${i.code}] ${i.message}`).join("\n") : "시각 결함 없음 (OK)";
  });

  modal.querySelector("#aiScriptBtn")?.addEventListener("click", async () => {
    const persona = modal.querySelector("#aiPersonaSelect")?.value || "cio";
    const res = await api.aiPresenterScript({ ir: state.ir, totalMinutes: 15, persona });
    if (Array.isArray(res.scripts) && state.ir?.slides) {
      pushUndoSnapshot();
      res.scripts.forEach((sc, i) => { if (state.ir.slides[i]) state.ir.slides[i].speakerNotes = sc.script; });
      window.dispatchEvent(new CustomEvent("fdai:deck-mutated", { detail: { forceSync: true } }));
      out.textContent = res.scripts.map((s) => `Slide ${s.slideIndex + 1} (${s.speakingTimeSec}s): ${s.script}`).join("\n");
    }
  });

  modal.querySelector("#aiQaAppendBtn")?.addEventListener("click", async () => {
    const persona = modal.querySelector("#aiPersonaSelect")?.value || "cio";
    const res = await api.aiGenerateQa({ ir: state.ir, persona });
    if (Array.isArray(res.slides) && state.ir?.slides) {
      pushUndoSnapshot();
      state.ir.slides.push(...res.slides);
      window.dispatchEvent(new CustomEvent("fdai:deck-mutated", { detail: { forceSync: true, rerenderStage: true } }));
      out.textContent = `Q&A 및 Appendix 슬라이드 ${res.slides.length}장이 덱 끝에 추가되었습니다.`;
    }
  });

  const runTranslate = async (targetLang) => {
    const res = await api.aiTranslateDeck({ ir: state.ir, targetLang });
    if (res.ir) {
      pushUndoSnapshot();
      state.ir = res.ir;
      window.dispatchEvent(new CustomEvent("fdai:deck-mutated", { detail: { forceSync: true, rerenderStage: true } }));
      out.textContent = `${targetLang.toUpperCase()} 번역 Auto-Fit 적용 완료 (배율 ${res.autoFitFontScale}, 변환 필드 ${res.translatedFields ?? 0}건)`;
    }
  };
  modal.querySelector("#aiTranslateEnBtn")?.addEventListener("click", () => runTranslate("en"));
  modal.querySelector("#aiTranslateKoBtn")?.addEventListener("click", () => runTranslate("ko"));
}

export function openQaExportModal() {
  const modal = createModalShell("psQaExportModal", "품질 감사 · 핀 코멘트 · 다중 형식 내보내기", `
    <div style="display:flex;flex-direction:column;gap:14px;">
      <section style="background:#1E293B;border:1px solid #334155;border-radius:10px;padding:12px;">
        <div style="font-size:13px;font-weight:700;margin-bottom:8px;">다중 형식 내보내기</div>
        <div style="display:flex;flex-wrap:wrap;gap:8px;">
          <button type="button" id="expHandoutBtn" style="padding:7px 12px;border-radius:8px;border:0;background:#2563EB;color:#fff;cursor:pointer;font-size:12px;">핸드아웃 PDF HTML (4장/쪽)</button>
          <button type="button" id="expMarpBtn" style="padding:7px 12px;border-radius:8px;border:1px solid #334155;background:#0F172A;color:#F8FAFC;cursor:pointer;font-size:12px;">Markdown (Marp)</button>
          <button type="button" id="expZipBtn" style="padding:7px 12px;border-radius:8px;border:1px solid #334155;background:#0F172A;color:#F8FAFC;cursor:pointer;font-size:12px;">SVG 4K ZIP</button>
          <button type="button" id="expOfflineBtn" style="padding:7px 12px;border-radius:8px;border:1px solid #334155;background:#0F172A;color:#F8FAFC;cursor:pointer;font-size:12px;">오프라인 단일 HTML 번들</button>
        </div>
      </section>
      <section style="background:#1E293B;border:1px solid #334155;border-radius:10px;padding:12px;">
        <div style="font-size:13px;font-weight:700;margin-bottom:8px;">현재 슬라이드(#${(state.activeSlideIndex ?? 0) + 1}) 핀 코멘트</div>
        <div style="display:flex;gap:6px;margin-bottom:8px;">
          <input id="proCommentText" type="text" placeholder="검토 코멘트 입력..." style="flex:1;background:#0F172A;color:#F8FAFC;border:1px solid #334155;border-radius:6px;padding:7px;font-size:12px;"/>
          <button type="button" id="proAddCommentBtn" style="padding:7px 12px;border-radius:8px;border:0;background:#10B981;color:#fff;cursor:pointer;font-size:12px;">핀 추가</button>
        </div>
        <div id="proCommentList" style="display:flex;flex-direction:column;gap:6px;max-height:130px;overflow:auto;"></div>
      </section>
      <section style="background:#1E293B;border:1px solid #334155;border-radius:10px;padding:12px;">
        <div style="display:flex;justify-content:space-between;align-items:center;">
          <strong style="font-size:13px;">팩트 신선도 · 플러그인 상태</strong>
          <button type="button" id="qaFreshnessBtn" style="padding:5px 10px;border-radius:6px;border:1px solid #334155;background:#0F172A;color:#F8FAFC;cursor:pointer;font-size:11px;">검사 실행</button>
        </div>
        <div id="qaFreshnessOut" style="margin-top:8px;font-size:12px;color:#CBD5E1;"></div>
      </section>
    </div>
  `);

  const slug = (state.ir?.meta?.title || "deck").replace(/[^a-zA-Z0-9가-힣_-]+/g, "-");
  modal.querySelector("#expHandoutBtn")?.addEventListener("click", async () => {
    const res = await api.ioHandoutHtml({ ir: state.ir, slidesPerPage: 4, includeNotes: true });
    downloadTextFile(`${slug}-handout.html`, res.html, "text/html;charset=utf-8");
    showToast("핸드아웃 인쇄 HTML을 다운로드했습니다.");
  });
  modal.querySelector("#expMarpBtn")?.addEventListener("click", async () => {
    const res = await api.ioExportMarkdown({ ir: state.ir, format: "marp" });
    downloadTextFile(`${slug}.marp.md`, res.markdown, "text/markdown;charset=utf-8");
    showToast("Marp Markdown을 다운로드했습니다.");
  });
  modal.querySelector("#expOfflineBtn")?.addEventListener("click", async () => {
    const res = await api.ioOfflineBundle({ ir: state.ir });
    downloadTextFile(`${slug}-offline.html`, res.html, "text/html;charset=utf-8");
    showToast("단일 파일 오프라인 HTML 번들을 다운로드했습니다.");
  });
  modal.querySelector("#expZipBtn")?.addEventListener("click", async () => {
    const blob = await api.ioExportZip({ ir: state.ir, resolution: "4k" });
    const url = URL.createObjectURL(blob);
    const a = document.createElement("a");
    a.href = url;
    a.download = `${slug}-4k-slides.zip`;
    a.click();
    URL.revokeObjectURL(url);
    showToast("4K SVG 슬라이드 ZIP을 다운로드했습니다.");
  });

  const refreshComments = async () => {
    const list = modal.querySelector("#proCommentList");
    if (!list) return;
    const res = await api.listComments(state.activeDeckId || "sample", state.activeSlideIndex ?? 0);
    const items = res.threads ?? [];
    list.innerHTML = items.length === 0
      ? "<span style='font-size:12px;color:#94A3B8;'>미해결 코멘트가 없습니다.</span>"
      : items.map((t) => `<div style="display:flex;justify-content:space-between;align-items:center;background:#0F172A;border:1px solid #334155;border-radius:6px;padding:6px 8px;font-size:12px;">
          <span><strong>${escapeHtml(t.author)}</strong>: ${escapeHtml(t.text)}</span>
          <button type="button" data-resolve-cmt="${escapeHtml(t.id)}" style="padding:3px 8px;border-radius:6px;border:1px solid #334155;background:#1E293B;color:#38BDF8;cursor:pointer;font-size:11px;">해결</button>
        </div>`).join("");
    list.querySelectorAll("[data-resolve-cmt]").forEach((btn) => {
      btn.addEventListener("click", async () => {
        await api.resolveComment(btn.getAttribute("data-resolve-cmt"), true);
        refreshComments();
        showToast("코멘트를 해결 처리했습니다.");
      });
    });
  };
  refreshComments();

  modal.querySelector("#proAddCommentBtn")?.addEventListener("click", async () => {
    const input = modal.querySelector("#proCommentText");
    const text = input?.value.trim();
    if (!text) return;
    await api.addComment({ deckId: state.activeDeckId || "sample", slideIndex: state.activeSlideIndex ?? 0, author: "Operator", text });
    input.value = "";
    refreshComments();
    showToast("코멘트 핀이 저장되었습니다.");
  });

  modal.querySelector("#qaFreshnessBtn")?.addEventListener("click", async () => {
    const [fresh, plugs] = await Promise.all([
      api.qaFactsFreshness({ facts: state.facts ?? {}, maxAgeDays: 30 }),
      api.listPlugins(),
    ]);
    const out = modal.querySelector("#qaFreshnessOut");
    if (out) {
      out.textContent = `팩트 신선도: ${fresh.ok ? "정상" : `만료 ${fresh.expired?.length ?? 0}건`} (총 ${fresh.total ?? 0}항목) · 로드된 플러그인: ${plugs.plugins?.length ?? 0}건`;
    }
  });
}

export function initStudioProModals() {
  window.addEventListener("fdai:open-insert-pro-modal", (e) => openInsertProModal(e.detail?.tab));
  window.addEventListener("fdai:open-ai-pro-modal", () => openAiProModal());
  window.addEventListener("fdai:open-qa-export-modal", () => openQaExportModal());
}
