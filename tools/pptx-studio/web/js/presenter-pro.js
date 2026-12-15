/** Visual Dual-Screen Presenter Studio (real rendered slides, teleprompter WPM pacing, B/W curtain, live Audience Window BroadcastChannel mirror, rehearsal analytics bar chart). */
import { api } from "./api.js";
import { getStageDimensions, sanitizeSlideNode } from "./stage.js";
import { escapeHtml, showToast, state } from "./state.js";

const CHANNEL_NAME = "fdai-pptx-presenter";
let bc = null;
let inkCanvas = null;
let laserDot = null;
let inkMode = "none";
let drawing = false;
let presenterSessionId = null;

function getChannel() {
  if (!bc && typeof BroadcastChannel !== "undefined") {
    bc = new BroadcastChannel(CHANNEL_NAME);
  }
  return bc;
}

function mountRenderedSlidePreview(container, slideIdx, fallbackSlide) {
  if (!container) return;
  container.innerHTML = "";
  const rendered = state.parsedSlideElements?.[slideIdx] ?? state.renderedSlides?.[slideIdx];
  const { wPx, hPx } = getStageDimensions();
  if (rendered) {
    const stageWrap = document.createElement("div");
    stageWrap.style.cssText = "position:relative;width:100%;height:100%;display:flex;align-items:center;justify-content:center;overflow:hidden;";
    const rect = container.getBoundingClientRect();
    const availW = Math.max(240, rect.width - 12);
    const availH = Math.max(135, rect.height - 12);
    const scale = Math.min(availW / wPx, availH / hPx);
    const box = document.createElement("div");
    box.style.cssText = `position:relative;width:${Math.round(wPx * scale)}px;height:${Math.round(hPx * scale)}px;overflow:hidden;border-radius:6px;box-shadow:0 12px 36px rgba(0,0,0,0.45);background:#FFFFFF;`;
    const node = sanitizeSlideNode(rendered);
    node.style.position = "relative";
    node.style.width = `${wPx}px`;
    node.style.height = `${hPx}px`;
    node.style.transform = `scale(${scale})`;
    node.style.transformOrigin = "top left";
    node.style.pointerEvents = "none";
    box.appendChild(node);
    stageWrap.appendChild(box);
    container.appendChild(stageWrap);
    return;
  }
  const title = typeof fallbackSlide?.title === "string"
    ? fallbackSlide.title
    : (Array.isArray(fallbackSlide?.title) ? fallbackSlide.title.map((r) => (typeof r === "string" ? r : (r?.text ?? ""))).join("") : `Slide ${slideIdx + 1}`);
  container.innerHTML = `<div style="padding:24px;"><h2 style="margin:0 0 10px 0;">${escapeHtml(title)}</h2><p style="color:#CBD5E1;font-size:15px;">${escapeHtml(String(fallbackSlide?.subtitle ?? ""))}</p></div>`;
}

function mountInkCanvas(container, ch) {
  inkCanvas?.remove();
  const canvas = document.createElement("canvas");
  canvas.id = "psInkCanvas";
  canvas.style.cssText = "position:absolute;inset:0;width:100%;height:100%;pointer-events:none;z-index:20;";
  container.style.position = "relative";
  container.appendChild(canvas);

  const syncSize = () => {
    const rect = container.getBoundingClientRect();
    canvas.width = Math.max(320, Math.round(rect.width));
    canvas.height = Math.max(200, Math.round(rect.height));
  };
  syncSize();
  const ctx = canvas.getContext("2d");
  let lastNorm = null;

  canvas.addEventListener("pointerdown", (e) => {
    if (inkMode !== "pen" || !ctx) return;
    drawing = true;
    const rect = canvas.getBoundingClientRect();
    const x = e.clientX - rect.left;
    const y = e.clientY - rect.top;
    ctx.strokeStyle = "#EF4444";
    ctx.lineWidth = 3;
    ctx.lineCap = "round";
    ctx.beginPath();
    ctx.moveTo(x, y);
    lastNorm = { x: x / Math.max(1, rect.width), y: y / Math.max(1, rect.height) };
  });
  canvas.addEventListener("pointermove", (e) => {
    if (!drawing || inkMode !== "pen" || !ctx) return;
    const rect = canvas.getBoundingClientRect();
    const x = e.clientX - rect.left;
    const y = e.clientY - rect.top;
    ctx.lineTo(x, y);
    ctx.stroke();
    const nextNorm = { x: x / Math.max(1, rect.width), y: y / Math.max(1, rect.height) };
    if (lastNorm) {
      ch?.postMessage({ type: "ink-seg", x1: lastNorm.x, y1: lastNorm.y, x2: nextNorm.x, y2: nextNorm.y });
    }
    lastNorm = nextNorm;
  });
  const stopDraw = () => { drawing = false; lastNorm = null; };
  canvas.addEventListener("pointerup", stopDraw);
  canvas.addEventListener("pointerleave", stopDraw);
  inkCanvas = canvas;
  return canvas;
}

function showRehearsalReportModal(dwellBySlide, slides, targetSecPerSlide, totalSec) {
  document.getElementById("psRehearsalReportModal")?.remove();
  const modal = document.createElement("div");
  modal.id = "psRehearsalReportModal";
  modal.style.cssText = "position:fixed;inset:0;z-index:9800;background:rgba(2,6,23,0.75);backdrop-filter:blur(6px);display:flex;align-items:center;justify-content:center;padding:24px;font-family:Pretendard,sans-serif;color:#F8FAFC;";
  const maxSec = Math.max(targetSecPerSlide, ...dwellBySlide.map((s) => Math.round(s)), 10);
  const rows = slides.map((s, i) => {
    const sec = Math.round(dwellBySlide[i] ?? 0);
    const pct = Math.min(100, Math.round((sec / maxSec) * 100));
    const over = sec > targetSecPerSlide;
    const title = typeof s.title === "string" ? s.title : `Slide ${i + 1}`;
    return `<div style="display:grid;grid-template-columns:160px 1fr 72px;gap:10px;align-items:center;margin-bottom:8px;font-size:12px;">
      <div style="overflow:hidden;text-overflow:ellipsis;white-space:nowrap;color:#CBD5E1;">#${i + 1} ${escapeHtml(title)}</div>
      <div style="height:14px;background:#1E293B;border-radius:999px;overflow:hidden;">
        <div style="width:${pct}%;height:100%;background:${over ? "#F59E0B" : "#38BDF8"};border-radius:999px;"></div>
      </div>
      <div style="text-align:right;font-family:monospace;color:${over ? "#FBBF24" : "#94A3B8"};">${sec}s${over ? " !" : ""}</div>
    </div>`;
  }).join("");

  modal.innerHTML = `<div style="width:min(640px,94vw);max-height:82vh;overflow:auto;background:#0F172A;border:1px solid #334155;border-radius:14px;padding:20px;box-shadow:0 24px 64px rgba(0,0,0,0.5);">
    <div style="display:flex;justify-content:space-between;align-items:center;margin-bottom:14px;">
      <div>
        <strong style="font-size:16px;">리허설 페이싱 분석 리포트</strong>
        <div style="font-size:12px;color:#94A3B8;margin-top:2px;">총 발표 시간 ${Math.floor(totalSec / 60)}분 ${totalSec % 60}초 · 슬라이드 목표 ${targetSecPerSlide}초/장</div>
      </div>
      <button type="button" id="psRehReportClose" style="background:#1E293B;color:#F8FAFC;border:1px solid #334155;border-radius:8px;padding:6px 12px;cursor:pointer;">닫기</button>
    </div>
    ${rows}
  </div>`;
  document.body.appendChild(modal);
  modal.querySelector("#psRehReportClose")?.addEventListener("click", () => modal.remove());
  modal.addEventListener("click", (e) => { if (e.target === modal) modal.remove(); });
}

export function openPresenterView() {
  const ch = getChannel();
  const slides = state.ir?.slides ?? [];
  if (slides.length === 0) return;
  let idx = state.activeSlideIndex ?? 0;
  presenterSessionId = `reh-${Date.now()}`;
  const startMs = Date.now();
  let slideEnteredMs = Date.now();
  const dwellBySlide = new Array(slides.length).fill(0);
  const targetSecPerSlide = 90;
  let noteFontSize = 15;
  let curtainMode = "none";
  let autoScrollTimer = null;
  inkMode = "none";

  document.getElementById("psPresenterOverlay")?.remove();
  const modal = document.createElement("div");
  modal.id = "psPresenterOverlay";
  modal.style.cssText = "position:fixed;inset:0;z-index:9700;background:#020617;color:#F8FAFC;display:grid;grid-template-rows:1fr auto;gap:12px;padding:20px;font-family:Pretendard,sans-serif;";
  modal.innerHTML = `<div style="display:grid;grid-template-columns:1.45fr 1fr;gap:18px;min-height:0;">
    <div style="display:flex;flex-direction:column;gap:10px;min-height:0;">
      <div style="display:flex;justify-content:space-between;align-items:center;gap:10px;">
        <strong id="psPresHeader" style="font-size:15px;"></strong>
        <div style="display:flex;align-items:center;gap:10px;">
          <span id="psPresPacingPill" style="font-size:11px;font-weight:700;padding:3px 10px;border-radius:999px;background:#064E3B;color:#6EE7B7;">정상 페이싱</span>
          <span id="psPresTimer" style="font-family:monospace;font-size:18px;color:#38BDF8;">00:00</span>
        </div>
      </div>
      <div id="psPresStageCard" style="position:relative;background:#0F172A;border:1px solid #334155;border-radius:12px;flex:1;overflow:hidden;min-height:260px;">
        <div id="psPresSlideMount" style="position:absolute;inset:0;"></div>
        <div id="psPresCurtain" style="display:none;position:absolute;inset:0;z-index:24;align-items:center;justify-content:center;font-size:18px;font-weight:700;"></div>
      </div>
      <div style="display:flex;gap:8px;flex-wrap:wrap;align-items:center;">
        <button type="button" id="psPresPrev" style="padding:7px 12px;border-radius:8px;border:1px solid #334155;background:#1E293B;color:#F8FAFC;cursor:pointer;">← 이전</button>
        <button type="button" id="psPresNext" style="padding:7px 12px;border-radius:8px;border:1px solid #334155;background:#1E293B;color:#F8FAFC;cursor:pointer;">다음 →</button>
        <button type="button" id="psPresLaser" style="padding:7px 12px;border-radius:8px;border:1px solid #334155;background:#1E293B;color:#F8FAFC;cursor:pointer;">레이저</button>
        <button type="button" id="psPresPen" style="padding:7px 12px;border-radius:8px;border:1px solid #334155;background:#1E293B;color:#F8FAFC;cursor:pointer;">판서 펜</button>
        <button type="button" id="psPresClearInk" style="padding:7px 12px;border-radius:8px;border:1px solid #334155;background:#1E293B;color:#F8FAFC;cursor:pointer;">지우기</button>
        <button type="button" id="psPresBlackout" style="padding:7px 12px;border-radius:8px;border:1px solid #334155;background:#1E293B;color:#F8FAFC;cursor:pointer;">블랙아웃 (B)</button>
        <button type="button" id="psPresWhiteout" style="padding:7px 12px;border-radius:8px;border:1px solid #334155;background:#1E293B;color:#F8FAFC;cursor:pointer;">화이트아웃 (W)</button>
        <button type="button" id="psPresAudienceBtn" style="padding:7px 12px;border-radius:8px;border:1px solid #2563EB;background:#1D4ED8;color:#FFFFFF;cursor:pointer;font-weight:600;">청중 창 열기</button>
        <button type="button" id="psPresClose" style="padding:7px 12px;border-radius:8px;border:1px solid #7F1D1D;background:#DC2626;color:#FFFFFF;cursor:pointer;margin-left:auto;">종료 (리허설 리포트)</button>
      </div>
    </div>
    <div style="display:flex;flex-direction:column;gap:12px;min-height:0;">
      <div style="background:#0F172A;border:1px solid #334155;border-radius:12px;padding:12px;display:flex;flex-direction:column;gap:8px;">
        <div style="display:flex;justify-content:space-between;align-items:center;">
          <span style="font-size:11px;color:#94A3B8;font-weight:700;">다음 슬라이드 미리보기</span>
          <span id="psPresNextTitle" style="font-size:12px;color:#E2E8F0;font-weight:600;"></span>
        </div>
        <div id="psPresNextMount" style="position:relative;height:175px;border-radius:8px;background:#020617;overflow:hidden;"></div>
      </div>
      <div style="background:#0F172A;border:1px solid #334155;border-radius:12px;padding:14px;flex:1;display:flex;flex-direction:column;min-height:0;">
        <div style="display:flex;justify-content:space-between;align-items:center;margin-bottom:8px;">
          <span style="font-size:11px;color:#94A3B8;font-weight:700;">텔레프롬프터 · 발표자 노트</span>
          <div style="display:flex;gap:6px;">
            <button type="button" id="psPresFontDown" style="padding:2px 8px;border-radius:6px;border:1px solid #334155;background:#1E293B;color:#F8FAFC;cursor:pointer;font-size:11px;">A-</button>
            <button type="button" id="psPresFontUp" style="padding:2px 8px;border-radius:6px;border:1px solid #334155;background:#1E293B;color:#F8FAFC;cursor:pointer;font-size:11px;">A+</button>
            <button type="button" id="psPresAutoScroll" style="padding:2px 8px;border-radius:6px;border:1px solid #334155;background:#1E293B;color:#F8FAFC;cursor:pointer;font-size:11px;">자동 스크롤</button>
          </div>
        </div>
        <div id="psPresNotes" style="font-size:15px;line-height:1.68;color:#E2E8F0;white-space:pre-wrap;overflow:auto;flex:1;"></div>
      </div>
    </div>
  </div>
  <div id="psPresStrip" style="display:flex;gap:6px;overflow-x:auto;padding:4px 0;"></div>`;
  document.body.appendChild(modal);

  const stageCard = modal.querySelector("#psPresStageCard");
  const slideMount = modal.querySelector("#psPresSlideMount");
  const nextMount = modal.querySelector("#psPresNextMount");
  const curtainEl = modal.querySelector("#psPresCurtain");
  const notesEl = modal.querySelector("#psPresNotes");
  const stripEl = modal.querySelector("#psPresStrip");
  const canvas = mountInkCanvas(stageCard, ch);

  const recordDwell = () => {
    const now = Date.now();
    dwellBySlide[idx] = (dwellBySlide[idx] ?? 0) + (now - slideEnteredMs) / 1000;
    slideEnteredMs = now;
  };

  const applyCurtain = (mode) => {
    curtainMode = curtainMode === mode ? "none" : mode;
    if (curtainMode === "none") {
      curtainEl.style.display = "none";
    } else {
      curtainEl.style.display = "flex";
      curtainEl.style.background = curtainMode === "black" ? "#000000" : "#FFFFFF";
      curtainEl.style.color = curtainMode === "black" ? "#94A3B8" : "#334155";
      curtainEl.textContent = curtainMode === "black" ? "화면 블랙아웃 (B 키로 해제)" : "화면 화이트아웃 (W 키로 해제)";
    }
    ch?.postMessage({ type: "curtain", mode: curtainMode });
  };

  const broadcastCurrentSlide = () => {
    const rendered = state.parsedSlideElements?.[idx] ?? state.renderedSlides?.[idx];
    const dims = getStageDimensions();
    ch?.postMessage({
      type: "slide-sync",
      slideIndex: idx,
      wPx: dims.wPx,
      hPx: dims.hPx,
      html: rendered ? rendered.outerHTML : "",
      title: typeof slides[idx]?.title === "string" ? slides[idx].title : `Slide ${idx + 1}`,
    });
  };

  const renderStrip = () => {
    stripEl.innerHTML = slides.map((s, i) => {
      const active = i === idx;
      const t = typeof s.title === "string" ? s.title : `Slide ${i + 1}`;
      return `<button type="button" data-strip-idx="${i}" style="flex:0 0 auto;padding:6px 10px;border-radius:8px;border:1px solid ${active ? "#38BDF8" : "#334155"};background:${active ? "#1E3A5F" : "#0F172A"};color:${active ? "#FFFFFF" : "#94A3B8"};cursor:pointer;font-size:11px;max-width:150px;overflow:hidden;text-overflow:ellipsis;white-space:nowrap;">#${i + 1} ${escapeHtml(t)}</button>`;
    }).join("");
    stripEl.querySelectorAll("[data-strip-idx]").forEach((btn) => {
      btn.addEventListener("click", () => {
        recordDwell();
        renderSlide(Number(btn.getAttribute("data-strip-idx") || 0));
      });
    });
  };

  const renderSlide = (nextIdx) => {
    idx = Math.max(0, Math.min(slides.length - 1, nextIdx));
    const cur = slides[idx] ?? {};
    const nxt = slides[idx + 1] ?? null;
    modal.querySelector("#psPresHeader").textContent = `비주얼 발표자 스튜디오 · Slide ${idx + 1} / ${slides.length}`;
    modal.querySelector("#psPresNextTitle").textContent = nxt ? (typeof nxt.title === "string" ? nxt.title : `Slide ${idx + 2}`) : "마지막 슬라이드";
    notesEl.innerHTML = escapeHtml(cur.speakerNotes || "등록된 발표자 노트가 없습니다.");
    notesEl.scrollTop = 0;
    mountRenderedSlidePreview(slideMount, idx, cur);
    if (nxt) {
      mountRenderedSlidePreview(nextMount, idx + 1, nxt);
    } else {
      nextMount.innerHTML = "<div style=\"height:100%;display:flex;align-items:center;justify-content:center;color:#64748B;font-size:12px;\">프레젠테이션 종료</div>";
    }
    canvas.getContext("2d")?.clearRect(0, 0, canvas.width, canvas.height);
    ch?.postMessage({ type: "ink-clear" });
    broadcastCurrentSlide();
    renderStrip();
    window.dispatchEvent(new CustomEvent("fdai:select-slide", { detail: { index: idx } }));
    api.rehearsalEnter({ sessionId: presenterSessionId, slideIndex: idx });
  };

  const timerId = setInterval(() => {
    const sec = Math.floor((Date.now() - startMs) / 1000);
    const mm = String(Math.floor(sec / 60)).padStart(2, "0");
    const ss = String(sec % 60).padStart(2, "0");
    const el = modal.querySelector("#psPresTimer");
    if (el) el.textContent = `${mm}:${ss}`;
    const slideElapsed = Math.round((dwellBySlide[idx] ?? 0) + (Date.now() - slideEnteredMs) / 1000);
    const pill = modal.querySelector("#psPresPacingPill");
    if (pill) {
      if (slideElapsed > targetSecPerSlide) {
        pill.textContent = `시간 초과 (+${slideElapsed - targetSecPerSlide}s)`;
        pill.style.background = "#78350F";
        pill.style.color = "#FCD34D";
      } else if (slideElapsed > targetSecPerSlide * 0.75) {
        pill.textContent = `마무리 준비 (${slideElapsed}/${targetSecPerSlide}s)`;
        pill.style.background = "#1E3A8A";
        pill.style.color = "#93C5FD";
      } else {
        pill.textContent = `정상 페이싱 (${slideElapsed}/${targetSecPerSlide}s)`;
        pill.style.background = "#064E3B";
        pill.style.color = "#6EE7B7";
      }
    }
  }, 500);

  const onLaserMove = (ev) => {
    if (inkMode !== "laser") return;
    if (!laserDot) {
      laserDot = document.createElement("div");
      laserDot.style.cssText = "position:fixed;width:14px;height:14px;border-radius:999px;background:#EF4444;box-shadow:0 0 18px 5px rgba(239,68,68,0.85);pointer-events:none;z-index:9900;";
      document.body.appendChild(laserDot);
    }
    laserDot.style.left = `${ev.clientX - 7}px`;
    laserDot.style.top = `${ev.clientY - 7}px`;
    const rect = stageCard.getBoundingClientRect();
    const nx = (ev.clientX - rect.left) / Math.max(1, rect.width);
    const ny = (ev.clientY - rect.top) / Math.max(1, rect.height);
    if (nx >= 0 && nx <= 1 && ny >= 0 && ny <= 1) {
      ch?.postMessage({ type: "laser", nx, ny, visible: true });
    }
  };
  document.addEventListener("pointermove", onLaserMove);

  const onKeyDown = (ev) => {
    if (ev.key === "ArrowRight" || ev.key === "PageDown" || ev.key === " ") {
      ev.preventDefault();
      recordDwell();
      renderSlide(idx + 1);
    } else if (ev.key === "ArrowLeft" || ev.key === "PageUp") {
      ev.preventDefault();
      recordDwell();
      renderSlide(idx - 1);
    } else if (ev.key.toLowerCase() === "b") {
      applyCurtain("black");
    } else if (ev.key.toLowerCase() === "w") {
      applyCurtain("white");
    } else if (ev.key.toLowerCase() === "e") {
      canvas.getContext("2d")?.clearRect(0, 0, canvas.width, canvas.height);
      ch?.postMessage({ type: "ink-clear" });
    } else if (ev.key === "Escape") {
      cleanupAndClose();
    }
  };
  document.addEventListener("keydown", onKeyDown);

  const cleanupAndClose = async () => {
    recordDwell();
    clearInterval(timerId);
    if (autoScrollTimer) clearInterval(autoScrollTimer);
    document.removeEventListener("pointermove", onLaserMove);
    document.removeEventListener("keydown", onKeyDown);
    laserDot?.remove();
    laserDot = null;
    modal.remove();
    const totalSec = Math.max(1, Math.round((Date.now() - startMs) / 1000));
    await api.rehearsalFinish({ sessionId: presenterSessionId });
    showRehearsalReportModal(dwellBySlide, slides, targetSecPerSlide, totalSec);
  };

  modal.querySelector("#psPresPrev")?.addEventListener("click", () => { recordDwell(); renderSlide(idx - 1); });
  modal.querySelector("#psPresNext")?.addEventListener("click", () => { recordDwell(); renderSlide(idx + 1); });
  modal.querySelector("#psPresLaser")?.addEventListener("click", () => {
    inkMode = inkMode === "laser" ? "none" : "laser";
    canvas.style.pointerEvents = "none";
    if (inkMode !== "laser") {
      laserDot?.remove();
      laserDot = null;
      ch?.postMessage({ type: "laser", visible: false });
    }
    showToast(inkMode === "laser" ? "레이저 포인터 활성화 (청중 창 실시간 미러링)" : "레이저 포인터 해제");
  });
  modal.querySelector("#psPresPen")?.addEventListener("click", () => {
    inkMode = inkMode === "pen" ? "none" : "pen";
    canvas.style.pointerEvents = inkMode === "pen" ? "auto" : "none";
    laserDot?.remove();
    laserDot = null;
    showToast(inkMode === "pen" ? "라이브 판서 펜 활성화 (청중 창 미러링)" : "판서 펜 해제");
  });
  modal.querySelector("#psPresClearInk")?.addEventListener("click", () => {
    canvas.getContext("2d")?.clearRect(0, 0, canvas.width, canvas.height);
    ch?.postMessage({ type: "ink-clear" });
  });
  modal.querySelector("#psPresBlackout")?.addEventListener("click", () => applyCurtain("black"));
  modal.querySelector("#psPresWhiteout")?.addEventListener("click", () => applyCurtain("white"));
  modal.querySelector("#psPresAudienceBtn")?.addEventListener("click", () => {
    window.open(`${location.origin}${location.pathname}?mode=audience`, "fdai-pptx-audience", "width=1280,height=760");
    setTimeout(broadcastCurrentSlide, 600);
    showToast("청중 전용 창이 열렸습니다 (실시간 동기화).");
  });
  modal.querySelector("#psPresFontDown")?.addEventListener("click", () => {
    noteFontSize = Math.max(12, noteFontSize - 2);
    notesEl.style.fontSize = `${noteFontSize}px`;
  });
  modal.querySelector("#psPresFontUp")?.addEventListener("click", () => {
    noteFontSize = Math.min(28, noteFontSize + 2);
    notesEl.style.fontSize = `${noteFontSize}px`;
  });
  modal.querySelector("#psPresAutoScroll")?.addEventListener("click", (e) => {
    if (autoScrollTimer) {
      clearInterval(autoScrollTimer);
      autoScrollTimer = null;
      e.target.textContent = "자동 스크롤";
    } else {
      autoScrollTimer = setInterval(() => { notesEl.scrollTop += 1; }, 80);
      e.target.textContent = "스크롤 정지";
    }
  });
  modal.querySelector("#psPresClose")?.addEventListener("click", cleanupAndClose);

  renderSlide(idx);
}

export function initAudienceWindowMode() {
  const params = new URLSearchParams(location.search);
  if (params.get("mode") !== "audience") return false;
  document.body.innerHTML = `<div id="psAudienceRoot" style="position:fixed;inset:0;background:#020617;display:flex;align-items:center;justify-content:center;overflow:hidden;font-family:Pretendard,sans-serif;color:#F8FAFC;">
    <div id="psAudienceStage" style="position:relative;display:flex;align-items:center;justify-content:center;width:100%;height:100%;">
      <div style="color:#94A3B8;font-size:16px;">발표자 창과 연결 대기 중...</div>
    </div>
    <canvas id="psAudienceInk" style="position:fixed;inset:0;width:100%;height:100%;pointer-events:none;z-index:20;"></canvas>
    <div id="psAudienceLaser" style="display:none;position:fixed;width:16px;height:16px;border-radius:999px;background:#EF4444;box-shadow:0 0 22px 6px rgba(239,68,68,0.9);pointer-events:none;z-index:25;"></div>
    <div id="psAudienceCurtain" style="display:none;position:fixed;inset:0;z-index:30;"></div>
  </div>`;
  const stage = document.getElementById("psAudienceStage");
  const ink = document.getElementById("psAudienceInk");
  const laser = document.getElementById("psAudienceLaser");
  const curtain = document.getElementById("psAudienceCurtain");
  const syncInkSize = () => {
    ink.width = window.innerWidth;
    ink.height = window.innerHeight;
  };
  syncInkSize();
  window.addEventListener("resize", syncInkSize);
  const ctx = ink.getContext("2d");

  const ch = getChannel();
  ch?.addEventListener("message", (ev) => {
    const msg = ev.data ?? {};
    if (msg.type === "slide-sync") {
      ctx?.clearRect(0, 0, ink.width, ink.height);
      if (msg.html) {
        const wPx = msg.wPx || 1536;
        const hPx = msg.hPx || 864;
        const scale = Math.min(window.innerWidth / wPx, window.innerHeight / hPx);
        stage.innerHTML = `<div style="position:relative;width:${Math.round(wPx * scale)}px;height:${Math.round(hPx * scale)}px;overflow:hidden;background:#FFFFFF;"></div>`;
        const tpl = document.createElement("template");
        tpl.innerHTML = msg.html;
        const node = sanitizeSlideNode(tpl.content.firstElementChild);
        if (node) {
          node.style.transform = `scale(${scale})`;
          node.style.transformOrigin = "top left";
          stage.firstElementChild.appendChild(node);
        }
      } else {
        stage.innerHTML = `<h1 style="font-size:36px;">${escapeHtml(msg.title || "")}</h1>`;
      }
    } else if (msg.type === "laser") {
      if (msg.visible) {
        laser.style.display = "block";
        laser.style.left = `${Math.round(msg.nx * window.innerWidth) - 8}px`;
        laser.style.top = `${Math.round(msg.ny * window.innerHeight) - 8}px`;
      } else {
        laser.style.display = "none";
      }
    } else if (msg.type === "ink-seg" && ctx) {
      ctx.strokeStyle = "#EF4444";
      ctx.lineWidth = 4;
      ctx.lineCap = "round";
      ctx.beginPath();
      ctx.moveTo(msg.x1 * ink.width, msg.y1 * ink.height);
      ctx.lineTo(msg.x2 * ink.width, msg.y2 * ink.height);
      ctx.stroke();
    } else if (msg.type === "ink-clear") {
      ctx?.clearRect(0, 0, ink.width, ink.height);
    } else if (msg.type === "curtain") {
      if (msg.mode === "black" || msg.mode === "white") {
        curtain.style.display = "block";
        curtain.style.background = msg.mode === "black" ? "#000000" : "#FFFFFF";
      } else {
        curtain.style.display = "none";
      }
    }
  });
  return true;
}

export function initPresenterPro() {
  initAudienceWindowMode();
  window.addEventListener("fdai:open-presenter-view", openPresenterView);
  window.addEventListener("keydown", (ev) => {
    if (ev.key === "F5" && ev.shiftKey && state.view === "editor") {
      ev.preventDefault();
      openPresenterView();
    }
  });
}
