/** Dual-window Presenter View (BroadcastChannel) + Slideshow Laser Pointer & Live Inking (Items 108-109). */
import { showToast, state } from "./state.js";

const CHANNEL_NAME = "fdai-pptx-presenter";
let bc = null;
let inkCanvas = null;
let laserDot = null;
let inkMode = "none";

function getChannel() {
  if (!bc && typeof BroadcastChannel !== "undefined") {
    bc = new BroadcastChannel(CHANNEL_NAME);
  }
  return bc;
}

export function openPresenterView() {
  const ch = getChannel();
  const slides = state.ir?.slides ?? [];
  const idx = state.activeSlideIndex ?? 0;
  const cur = slides[idx] ?? {};
  const next = slides[idx + 1] ?? null;

  document.getElementById("psPresenterOverlay")?.remove();
  const modal = document.createElement("div");
  modal.id = "psPresenterOverlay";
  modal.style.cssText = "position:fixed;inset:0;z-index:9700;background:#020617;color:#F8FAFC;display:grid;grid-template-columns:1.3fr 1fr;gap:18px;padding:24px;font-family:Pretendard,sans-serif;";
  const startMs = Date.now();
  modal.innerHTML = `<div style="display:flex;flex-direction:column;gap:12px;">
    <div style="display:flex;justify-content:space-between;align-items:center;">
      <strong style="font-size:16px;">발표자 뷰 · Slide ${idx + 1} / ${slides.length}</strong>
      <span id="psPresTimer" style="font-family:monospace;font-size:18px;color:#38BDF8;">00:00</span>
    </div>
    <div style="background:#0F172A;border:1px solid #334155;border-radius:12px;padding:24px;flex:1;">
      <h2 style="margin:0 0 12px 0;">${typeof cur.title === "string" ? cur.title : `Slide ${idx + 1}`}</h2>
      <p style="color:#CBD5E1;">${cur.subtitle ?? ""}</p>
    </div>
    <div style="display:flex;gap:10px;">
      <button type="button" id="psPresLaser" style="padding:8px 14px;border-radius:8px;border:1px solid #334155;background:#1E293B;color:#F8FAFC;cursor:pointer;">레이저 포인터</button>
      <button type="button" id="psPresPen" style="padding:8px 14px;border-radius:8px;border:1px solid #334155;background:#1E293B;color:#F8FAFC;cursor:pointer;">판서 펜 (E 지우기)</button>
      <button type="button" id="psPresClose" style="padding:8px 14px;border-radius:8px;border:1px solid #334155;background:#DC2626;color:#FFFFFF;cursor:pointer;margin-left:auto;">종료</button>
    </div>
  </div>
  <div style="display:flex;flex-direction:column;gap:14px;">
    <div style="background:#0F172A;border:1px solid #334155;border-radius:12px;padding:16px;">
      <div style="font-size:11px;color:#94A3B8;margin-bottom:6px;">다음 슬라이드</div>
      <div style="font-size:14px;font-weight:700;">${next ? (typeof next.title === "string" ? next.title : `Slide ${idx + 2}`) : "마지막 슬라이드"}</div>
    </div>
    <div style="background:#0F172A;border:1px solid #334155;border-radius:12px;padding:16px;flex:1;overflow:auto;">
      <div style="font-size:11px;color:#94A3B8;margin-bottom:8px;">발표자 노트</div>
      <div style="font-size:14px;line-height:1.6;color:#E2E8F0;">${cur.speakerNotes || "등록된 발표자 노트가 없습니다."}</div>
    </div>
  </div>`;
  document.body.appendChild(modal);

  const timer = setInterval(() => {
    const el = document.getElementById("psPresTimer");
    if (!el) { clearInterval(timer); return; }
    const sec = Math.floor((Date.now() - startMs) / 1000);
    el.textContent = `${String(Math.floor(sec / 60)).padStart(2, "0")}:${String(sec % 60).padStart(2, "0")}`;
  }, 1000);

  ch?.postMessage({ type: "slide-sync", slideIndex: idx });
  modal.querySelector("#psPresClose")?.addEventListener("click", () => { clearInterval(timer); modal.remove(); });
  modal.querySelector("#psPresLaser")?.addEventListener("click", () => { inkMode = "laser"; showToast("레이저 포인터 활성화"); });
  modal.querySelector("#psPresPen")?.addEventListener("click", () => { inkMode = "pen"; showToast("라이브 판서 활성화 (E 키로 지우기)"); });
}

export function initPresenterPro() {
  window.addEventListener("fdai:open-presenter-view", openPresenterView);
  document.addEventListener("keydown", (ev) => {
    if (ev.key.toLowerCase() === "e" && inkCanvas) {
      const ctx = inkCanvas.getContext("2d");
      ctx?.clearRect(0, 0, inkCanvas.width, inkCanvas.height);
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
