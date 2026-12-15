/** Dual-window Presenter View (BroadcastChannel) + real Ink Canvas pointer drawing + slide navigation + RehearsalTracker timing (GAP-03). */
import { api } from "./api.js";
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

function mountInkCanvas(container) {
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

  canvas.addEventListener("pointerdown", (e) => {
    if (inkMode !== "pen" || !ctx) return;
    drawing = true;
    const rect = canvas.getBoundingClientRect();
    ctx.strokeStyle = "#EF4444";
    ctx.lineWidth = 3;
    ctx.lineCap = "round";
    ctx.beginPath();
    ctx.moveTo(e.clientX - rect.left, e.clientY - rect.top);
  });
  canvas.addEventListener("pointermove", (e) => {
    if (!drawing || inkMode !== "pen" || !ctx) return;
    const rect = canvas.getBoundingClientRect();
    ctx.lineTo(e.clientX - rect.left, e.clientY - rect.top);
    ctx.stroke();
  });
  const stopDraw = () => { drawing = false; };
  canvas.addEventListener("pointerup", stopDraw);
  canvas.addEventListener("pointerleave", stopDraw);
  inkCanvas = canvas;
  return canvas;
}

export function openPresenterView() {
  const ch = getChannel();
  const slides = state.ir?.slides ?? [];
  if (slides.length === 0) return;
  let idx = state.activeSlideIndex ?? 0;
  presenterSessionId = `reh-${Date.now()}`;
  const startMs = Date.now();
  inkMode = "none";

  document.getElementById("psPresenterOverlay")?.remove();
  const modal = document.createElement("div");
  modal.id = "psPresenterOverlay";
  modal.style.cssText = "position:fixed;inset:0;z-index:9700;background:#020617;color:#F8FAFC;display:grid;grid-template-columns:1.35fr 1fr;gap:18px;padding:24px;font-family:Pretendard,sans-serif;";
  modal.innerHTML = `<div style="display:flex;flex-direction:column;gap:12px;">
    <div style="display:flex;justify-content:space-between;align-items:center;">
      <strong id="psPresHeader" style="font-size:16px;"></strong>
      <span id="psPresTimer" style="font-family:monospace;font-size:18px;color:#38BDF8;">00:00</span>
    </div>
    <div id="psPresStageCard" style="background:#0F172A;border:1px solid #334155;border-radius:12px;padding:28px;flex:1;overflow:hidden;">
      <h2 id="psPresTitle" style="margin:0 0 12px 0;"></h2>
      <p id="psPresSub" style="color:#CBD5E1;font-size:15px;"></p>
    </div>
    <div style="display:flex;gap:8px;flex-wrap:wrap;">
      <button type="button" id="psPresPrev" style="padding:8px 14px;border-radius:8px;border:1px solid #334155;background:#1E293B;color:#F8FAFC;cursor:pointer;">← 이전</button>
      <button type="button" id="psPresNext" style="padding:8px 14px;border-radius:8px;border:1px solid #334155;background:#1E293B;color:#F8FAFC;cursor:pointer;">다음 →</button>
      <button type="button" id="psPresLaser" style="padding:8px 14px;border-radius:8px;border:1px solid #334155;background:#1E293B;color:#F8FAFC;cursor:pointer;">레이저 포인터</button>
      <button type="button" id="psPresPen" style="padding:8px 14px;border-radius:8px;border:1px solid #334155;background:#1E293B;color:#F8FAFC;cursor:pointer;">판서 펜 (E 지우기)</button>
      <button type="button" id="psPresClearInk" style="padding:8px 14px;border-radius:8px;border:1px solid #334155;background:#1E293B;color:#F8FAFC;cursor:pointer;">판서 지우기</button>
      <button type="button" id="psPresClose" style="padding:8px 14px;border-radius:8px;border:1px solid #334155;background:#DC2626;color:#FFFFFF;cursor:pointer;margin-left:auto;">종료 (리허설 리포트)</button>
    </div>
  </div>
  <div style="display:flex;flex-direction:column;gap:14px;">
    <div style="background:#0F172A;border:1px solid #334155;border-radius:12px;padding:16px;">
      <div style="font-size:11px;color:#94A3B8;margin-bottom:6px;">다음 슬라이드</div>
      <div id="psPresNextTitle" style="font-size:14px;font-weight:700;"></div>
    </div>
    <div style="background:#0F172A;border:1px solid #334155;border-radius:12px;padding:16px;flex:1;overflow:auto;">
      <div style="font-size:11px;color:#94A3B8;margin-bottom:8px;">발표자 노트</div>
      <div id="psPresNotes" style="font-size:14px;line-height:1.6;color:#E2E8F0;white-space:pre-wrap;"></div>
    </div>
  </div>`;
  document.body.appendChild(modal);

  const stageCard = modal.querySelector("#psPresStageCard");
  const canvas = mountInkCanvas(stageCard);

  const renderSlide = (nextIdx) => {
    idx = Math.max(0, Math.min(slides.length - 1, nextIdx));
    const cur = slides[idx] ?? {};
    const nxt = slides[idx + 1] ?? null;
    modal.querySelector("#psPresHeader").textContent = `발표자 뷰 · Slide ${idx + 1} / ${slides.length}`;
    modal.querySelector("#psPresTitle").textContent = typeof cur.title === "string" ? cur.title : `Slide ${idx + 1}`;
    modal.querySelector("#psPresSub").textContent = String(cur.subtitle ?? "");
    modal.querySelector("#psPresNextTitle").textContent = nxt ? (typeof nxt.title === "string" ? nxt.title : `Slide ${idx + 2}`) : "마지막 슬라이드";
    modal.querySelector("#psPresNotes").innerHTML = escapeHtml(cur.speakerNotes || "등록된 발표자 노트가 없습니다.");
    canvas.getContext("2d")?.clearRect(0, 0, canvas.width, canvas.height);
    ch?.postMessage({ type: "slide-sync", slideIndex: idx });
    window.dispatchEvent(new CustomEvent("fdai:select-slide", { detail: { index: idx } }));
    api.rehearsalEnter({ sessionId: presenterSessionId, slideIndex: idx, nowMs: Date.now() });
  };
  renderSlide(idx);

  const timer = setInterval(() => {
    const el = document.getElementById("psPresTimer");
    if (!el) { clearInterval(timer); return; }
    const sec = Math.floor((Date.now() - startMs) / 1000);
    el.textContent = `${String(Math.floor(sec / 60)).padStart(2, "0")}:${String(sec % 60).padStart(2, "0")}`;
  }, 1000);

  const cleanup = async () => {
    clearInterval(timer);
    inkMode = "none";
    laserDot?.remove();
    laserDot = null;
    inkCanvas = null;
    modal.remove();
    const report = await api.rehearsalFinish({ sessionId: presenterSessionId, nowMs: Date.now() });
    if (report?.ok) {
      showToast(`리허설 완료: 총 ${report.totalSec}초 (${report.perSlide?.length ?? 0}장 기록)`);
    }
  };

  modal.querySelector("#psPresPrev")?.addEventListener("click", () => renderSlide(idx - 1));
  modal.querySelector("#psPresNext")?.addEventListener("click", () => renderSlide(idx + 1));
  modal.querySelector("#psPresClose")?.addEventListener("click", cleanup);
  modal.querySelector("#psPresLaser")?.addEventListener("click", () => {
    inkMode = inkMode === "laser" ? "none" : "laser";
    canvas.style.pointerEvents = "none";
    if (inkMode !== "laser") { laserDot?.remove(); laserDot = null; }
    showToast(inkMode === "laser" ? "레이저 포인터 활성화" : "레이저 포인터 해제");
  });
  modal.querySelector("#psPresPen")?.addEventListener("click", () => {
    inkMode = inkMode === "pen" ? "none" : "pen";
    canvas.style.pointerEvents = inkMode === "pen" ? "auto" : "none";
    canvas.style.cursor = inkMode === "pen" ? "crosshair" : "default";
    showToast(inkMode === "pen" ? "라이브 판서 활성화 (드래그로 그리기, E 키 지우기)" : "판서 모드 해제");
  });
  modal.querySelector("#psPresClearInk")?.addEventListener("click", () => {
    canvas.getContext("2d")?.clearRect(0, 0, canvas.width, canvas.height);
    showToast("판서가 지워졌습니다.");
  });
}

export function initPresenterPro() {
  window.addEventListener("fdai:open-presenter-view", openPresenterView);
  document.addEventListener("keydown", (ev) => {
    if (!document.getElementById("psPresenterOverlay")) return;
    if (ev.key === "ArrowRight") document.getElementById("psPresNext")?.click();
    else if (ev.key === "ArrowLeft") document.getElementById("psPresPrev")?.click();
    else if (ev.key === "Escape") document.getElementById("psPresClose")?.click();
    else if (ev.key.toLowerCase() === "e" && inkCanvas) {
      inkCanvas.getContext("2d")?.clearRect(0, 0, inkCanvas.width, inkCanvas.height);
      showToast("판서가 지워졌습니다.");
    }
  });
  document.addEventListener("mousemove", (ev) => {
    if (inkMode !== "laser") return;
    if (!laserDot) {
      laserDot = document.createElement("div");
      laserDot.style.cssText = "position:fixed;width:14px;height:14px;border-radius:9999px;background:rgba(239,68,68,0.85);box-shadow:0 0 14px #EF4444;pointer-events:none;z-index:9999;";
      document.body.appendChild(laserDot);
    }
    laserDot.style.left = `${ev.clientX - 7}px`;
    laserDot.style.top = `${ev.clientY - 7}px`;
  });
}
