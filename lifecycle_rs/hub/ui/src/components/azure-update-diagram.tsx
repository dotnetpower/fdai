// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

// The Azure resources of the installation as a picture: what the update replaces, and how far it is.
import { useEffect, useRef, useState } from "preact/hooks";
import type { AzureInstallationResources } from "../api";
import { resourceGroups } from "../azure-resources";
import { tr, type HubLocale } from "../locale";

type Draw = (view: Record<string, unknown>, options: { isKo: boolean }) => string;
let loadedDraw: Draw | null = null;

/** The drawing belongs to the setup wizard, so both show the same picture. It is loaded from there when needed. */
function useDrawing(): Draw | "missing" | null {
  const [draw, setDraw] = useState<{ value: Draw | "missing" | null }>({ value: loadedDraw });
  useEffect(() => {
    if (loadedDraw) return;
    let active = true;
    void import("../../../assets/fdai_lifecycle_hub/setup_ui/network-diagram.js")
      .then(() => {
        loadedDraw = (globalThis as { __fdaiNetworkDiagram?: { updateDiagramSvg: Draw } }).__fdaiNetworkDiagram?.updateDiagramSvg ?? null;
        if (active) setDraw({ value: loadedDraw ?? "missing" });
      })
      .catch(() => { if (active) setDraw({ value: "missing" }); });
    return () => { active = false; };
  }, []);
  return draw.value;
}

/** Parsed as SVG, never as HTML, because the names come from Azure. */
function Picture({ svg, label }: { svg: string; label: string }) {
  const box = useRef<HTMLDivElement>(null);
  useEffect(() => {
    const parsed = new DOMParser().parseFromString(svg, "image/svg+xml").documentElement;
    box.current?.replaceChildren(...(parsed.localName === "svg" ? [document.importNode(parsed, true)] : []));
  }, [svg]);
  return <div class="lu-picture" ref={box} tabIndex={0} role="region" aria-label={label} />;
}

export type ResourcesState =
  | { phase: "idle" }
  | { phase: "loading" }
  | { phase: "ready"; data: AzureInstallationResources }
  | { phase: "failed"; detail: string };

const PART_TEXT: Readonly<Record<string, readonly [string, string]>> = {
  apps: ["apps", "앱 상태"],
  environment: ["Container Apps environment", "Container Apps 환경"],
  cluster: ["AKS cluster", "AKS 클러스터"],
  network: ["virtual network", "가상 네트워크"],
  routes: ["route table", "라우팅 테이블"],
  private_endpoints: ["private endpoints", "프라이빗 엔드포인트"],
};

export function AzureUpdateDiagram({ view, resources, locale, onRetry }: {
  /** From `updatePicture`. */
  view: Record<string, unknown>;
  resources: ResourcesState;
  locale: HubLocale;
  onRetry: () => void;
}) {
  const draw = useDrawing();
  const [large, setLarge] = useState(false);
  const dialog = useRef<HTMLDialogElement>(null);
  useEffect(() => { if (large) dialog.current?.showModal(); }, [large]);
  const data = resources.phase === "ready" ? resources.data : null;
  const svg = typeof draw === "function" ? draw(view, { isKo: locale === "ko" }) : "";
  const title = tr(locale, "Resources", "리소스 구성");
  const groups = data ? resourceGroups(data, locale) : [];
  const total = groups.reduce((sum, group) => sum + group.count, 0);
  const missing = [...new Set((data?.warnings ?? []).map((row) => {
    const name = PART_TEXT[row.part];
    return name ? tr(locale, name[0], name[1]) : row.part;
  }))];

  return (
    <section class="lu-card lu-diagram-card" aria-label={tr(locale, "Resources", "리소스 구성")}>
      <div class="lu-card-head">
        <h3>{tr(locale, "Resources", "리소스 구성")}</h3>
        {resources.phase === "loading" && (
          <span class="soft" role="status">
            <span class="lc-pick-spinner" aria-hidden="true" />
            {tr(locale, "Reading from Azure...", "Azure에서 읽는 중...")}
          </span>
        )}
        {data && <span class="soft">{tr(locale, `${total} resources`, `리소스 ${total}개`)}</span>}
        {svg && <button type="button" class="lc-text-btn" onClick={() => setLarge(true)}>{tr(locale, "Enlarge", "크게 보기")}</button>}
      </div>

      {svg && <Picture svg={svg} label={title} />}
      {draw === "missing" && (
        <p class="lu-diagram-note" role="status">{tr(locale, "The picture could not be loaded. Reload the page.", "그림을 불러오지 못했습니다. 페이지를 새로 고치세요.")}</p>
      )}
      {large && (
        <dialog ref={dialog} class="lu-picture-dialog" aria-label={title} onClose={() => setLarge(false)}>
          <button type="button" class="btn" onClick={() => dialog.current?.close()}>{tr(locale, "Close", "닫기")}</button>
          <Picture svg={svg} label={title} />
        </dialog>
      )}

      {(resources.phase === "failed" || missing.length > 0) && (
        <p class="lu-diagram-note" role="status">
          {resources.phase === "failed"
            ? tr(locale, `The resources could not be read from Azure. ${resources.detail}`, `Azure에서 리소스를 읽지 못했습니다. ${resources.detail}`)
            : tr(locale, `Azure did not return: ${missing.join(", ")}.`, `Azure에서 읽지 못한 항목: ${missing.join(", ")}`)}{" "}
          <button type="button" class="lc-text-btn" onClick={onRetry}>{tr(locale, "Read again", "다시 읽기")}</button>
        </p>
      )}

      {groups.length > 0 && (
        <details class="lc-disclosure lc-disclosure--inline lu-inventory">
          <summary>{groups.map((group) => `${group.title} ${group.count}`).join(" · ")}</summary>
          <div class="lu-inventory-grid">
            {groups.map((group) => (
              <section key={group.id}>
                <h4>{group.title}</h4>
                <dl>
                  {group.items.map((item) => (
                    <div key={item.type}>
                      <dt>{item.type}</dt>
                      {item.names.map((name) => <dd key={name} class="mono">{name}</dd>)}
                    </div>
                  ))}
                </dl>
              </section>
            ))}
          </div>
        </details>
      )}
    </section>
  );
}
