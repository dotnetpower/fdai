// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

    // Sort select
    const sortSelect = node("select", "cs-select cs-sbom-select");
    sortSelect.setAttribute("aria-label", t("정렬 기준", "Sort order"));
    [
      ["risk", t("정렬: 위험 우선", "Sort: Risk first")],
      ["cve", t("정렬: CVE 많은 순", "Sort: Most CVEs")],
      ["workloads", t("정렬: 워크로드 많은 순", "Sort: Most workloads")],
      ["name", t("정렬: 이름순", "Sort: Name (A-Z)")],
    ].forEach(([val, lbl]) => {
      const opt = node("option", "", lbl);
      opt.value = val;
      sortSelect.append(opt);
    });
    sortSelect.addEventListener("change", () => {
      state.sort = sortSelect.value;
      state.page = 1;
      renderBody();
    });

    const resetBtn = node("button", "cs-sbom-reset-btn", t("필터 초기화", "Reset filters"));
    resetBtn.type = "button";
    resetBtn.hidden = true;
    resetBtn.addEventListener("click", () => {
      const hadQuery = Boolean(state.query);
      state.query = "";
      qInput.value = "";
      state.statusFilter = "all";
      state.depFilter = "all";
      state.ecosystem = "all";
      ecoSelect.value = "all";
      state.license = "all";
      licSelect.value = "all";
      state.sort = "risk";
      sortSelect.value = "risk";
      state.page = 1;
      if (hadQuery && typeof opts.onSearch === "function") {
        opts.onSearch("");
      } else {
        renderBody();
      }
    });

    const resultMeta = node("span", "cs-sbom-result-meta");

    filterRow.append(depSeg, ecoSelect, licSelect, sortSelect, resetBtn, resultMeta);
    toolbar.append(searchForm, filterRow);
    root.append(toolbar);

    // 4. Table container + Pager
    const tableHost = node("div", "cs-sbom-table-host");
    root.append(tableHost);

    // 5. Master-Detail Right Drawer (embedded in root, modal overlay on open)
    const drawerBackdrop = node("div", "cs-sbom-backdrop");
    drawerBackdrop.hidden = true;
    const drawer = node("aside", "cs-sbom-drawer");
    drawer.setAttribute("role", "dialog");
    drawer.setAttribute("aria-modal", "true");
    drawer.setAttribute("aria-label", t("SBOM 패키지 상세 역추적", "SBOM package traceback details"));
    drawer.hidden = true;
    root.append(drawerBackdrop, drawer);

    let lastFocusedRow = null;

    function getFilteredSorted() {
      const qLow = state.query.trim().toLowerCase();
      let list = allItems.filter((it) => {
        if (state.statusFilter === "affected" && it.vexStatus !== "affected") return false;
        if (state.statusFilter === "forbidden" && !it.licenseForbidden) return false;
        if (state.statusFilter === "multi" && !it.multiVersion) return false;
        if (state.depFilter === "direct" && !it.direct) return false;
        if (state.depFilter === "transitive" && it.direct) return false;
        if (state.ecosystem !== "all" && it.ecosystem !== state.ecosystem) return false;
        if (state.license !== "all" && it.licenseLabel !== state.license) return false;
        if (qLow) {
          const hay = `${it.name} ${it.version} ${it.purl} ${it.repoId} ${it.ecosystem} ${it.licenseSpdx} ${it.licenseLabel} ${it.vulnerabilityIds.join(" ")}`.toLowerCase();
          if (!hay.includes(qLow)) return false;
        }
        return true;
      });

      list = list.slice().sort((a, b) => {
        if (state.sort === "name") {
          return a.name.localeCompare(b.name) || a.version.localeCompare(b.version);
        }
        if (state.sort === "cve") {
          return (b.vulnerabilityIds.length - a.vulnerabilityIds.length)
            || (a.vexRank - b.vexRank)
            || a.name.localeCompare(b.name);
        }
        if (state.sort === "workloads") {
          return (b.workloads.length - a.workloads.length)
            || (a.vexRank - b.vexRank)
            || a.name.localeCompare(b.name);
        }
        // Default: risk-first (Forbidden license -> VEX affected -> CVE count -> Direct -> Name)
        return (Number(b.licenseForbidden) - Number(a.licenseForbidden))
          || (a.vexRank - b.vexRank)
          || (b.vulnerabilityIds.length - a.vulnerabilityIds.length)
          || (Number(b.direct) - Number(a.direct))
          || a.name.localeCompare(b.name)
          || a.version.localeCompare(b.version);
      });
      return list;
    }

    exportBtn.addEventListener("click", () => {
      const targetItems = getFilteredSorted();
      const cdx = buildCycloneDxPayload(targetItems);
      if (typeof opts.onExport === "function") {
        opts.onExport(cdx, targetItems);
        return;
      }
      const blob = new Blob([JSON.stringify(cdx, null, 2)], { type: "application/json" });
      const url = URL.createObjectURL(blob);
      const a = document.createElement("a");
      a.href = url;
      a.download = "fdai-sbom-cyclonedx-1.5.json";
      document.body.appendChild(a);
      a.click();
      a.remove();
      setTimeout(() => URL.revokeObjectURL(url), 1000);
    });

    function closeDrawer() {
      state.selectedKey = null;
      drawer.hidden = true;
      drawerBackdrop.hidden = true;
      tableHost.querySelectorAll("tr.is-selected").forEach((tr) => {
        tr.classList.remove("is-selected");
        tr.setAttribute("aria-selected", "false");
      });
      if (lastFocusedRow && typeof lastFocusedRow.focus === "function" && lastFocusedRow.isConnected) {
        lastFocusedRow.focus();
      }
      lastFocusedRow = null;
    }

    drawerBackdrop.addEventListener("click", closeDrawer);
    const onGlobalKeydown = (ev) => {
      if (!root.isConnected) {
        if (typeof document.removeEventListener === "function") {
          document.removeEventListener("keydown", onGlobalKeydown);
        }
        return;
      }
      if (ev.key === "Escape" && !drawer.hidden) {
        ev.stopPropagation();
        closeDrawer();
      }
    };
    if (typeof document.addEventListener === "function") {
      document.addEventListener("keydown", onGlobalKeydown);
    } else {
      root.addEventListener("keydown", onGlobalKeydown);
    }

    function openDrawerFor(item, triggerEl) {
      if (!item) return;
      state.selectedKey = item.key;
      state.drawerWorkloadGroup = "all";
      state.drawerWorkloadQuery = "";
      state.drawerWorkloadExpanded = false;
      if (triggerEl) lastFocusedRow = triggerEl;
      tableHost.querySelectorAll("tr[data-sbom-key]").forEach((tr) => {
        const active = tr.getAttribute("data-sbom-key") === item.key;
        tr.classList.toggle("is-selected", active);
        tr.setAttribute("aria-selected", String(active));
      });
      renderDrawer(item);
      drawerBackdrop.hidden = false;
      drawer.hidden = false;
      const closeBtn = drawer.querySelector("[data-sbom-drawer-close]");
      if (closeBtn && typeof closeBtn.focus === "function") {
        closeBtn.focus({ preventScroll: true });
      }
    }

    function renderDrawer(item) {
      drawer.textContent = "";

      // Drawer Header
      const dHead = node("div", "cs-sbom-drawer-head");
      const dTitleWrap = node("div", "cs-sbom-drawer-title-wrap");
      const titleLine = node("div", "cs-sbom-drawer-title-line");
      titleLine.append(
        node("h4", "cs-sbom-drawer-title", item.name),
        node("span", "cs-sbom-ver-chip", item.version)
      );
      const badgeLine = node("div", "cs-sbom-drawer-badges");
      const vexPill = node("span", `cs-sbom-status-pill is-${item.vexTone}`);
      const vexDot = node("span", `cs-sbom-dot is-${item.vexTone}`);
      vexDot.setAttribute("aria-hidden", "true");
      vexPill.append(vexDot, document.createTextNode(item.vexLabel));
      badgeLine.append(
        vexPill,
        node("span", "cs-sbom-micro-chip", item.direct ? t("직접 의존성", "Direct") : t("전이 의존성", "Transitive")),
        node("span", "cs-sbom-micro-chip", item.ecosystem)
      );
      if (item.licenseForbidden) {
        badgeLine.append(node("span", "cs-sbom-status-pill is-danger", `${t("금지 라이선스", "Forbidden")}: ${item.licenseLabel}`));
      }
      dTitleWrap.append(titleLine, badgeLine);

      const closeBtn = node("button", "cs-sbom-drawer-close", "×");
      closeBtn.type = "button";
      closeBtn.setAttribute("data-sbom-drawer-close", "1");
      closeBtn.setAttribute("aria-label", t("상세 패널 닫기", "Close details panel"));
      closeBtn.addEventListener("click", closeDrawer);

      dHead.append(dTitleWrap, closeBtn);
      drawer.append(dHead);

      const dBody = node("div", "cs-sbom-drawer-body");

      // Section 1: CycloneDX Identity & PURL
      const idSec = node("section", "cs-sbom-dsec");
      idSec.append(node("div", "cs-sbom-dsec-title", t("패키지 식별 · CycloneDX 메타", "Package Identity · CycloneDX")));

      const purlBox = node("div", "cs-sbom-purl-box");
      purlBox.append(node("code", "cs-sbom-purl-code", item.purl));
      const copyBtn = node("button", "cs-ft-nav-btn", t("PURL 복사", "Copy PURL"));
      copyBtn.type = "button";
      copyBtn.addEventListener("click", () => {
        if (navigator.clipboard && typeof navigator.clipboard.writeText === "function") {
          navigator.clipboard.writeText(item.purl).catch(() => {});
        }
        copyBtn.textContent = t("복사됨", "Copied");
        setTimeout(() => { copyBtn.textContent = t("PURL 복사", "Copy PURL"); }, 1400);
      });
      purlBox.append(copyBtn);
      idSec.append(purlBox);

      const metaGrid = node("dl", "cs-sbom-meta-grid");
      [
        [t("저장소", "Repository"), item.repoId],
        [t("생태계", "Ecosystem"), item.ecosystem],
        [t("라이선스 (SPDX)", "License (SPDX)"), item.licenseForbidden ? `${item.licenseLabel} (${t("정책 위반", "Policy blocked")})` : `${item.licenseLabel}${item.licenseUnknown ? "" : ` (${t("허용", "Allowed")})`}`],
        [t("최근 관측", "Observed"), formatSbomTimestamp(item.observedAt)],
      ].forEach(([k, v]) => {
        const cell = node("div", "cs-sbom-meta-cell");
        cell.append(node("dt", "", k), node("dd", "", v));
        metaGrid.append(cell);
      });
      idSec.append(metaGrid);

      if (item.multiVersion && item.siblingVersions.length > 1) {
        const verBox = node("div", "cs-sbom-siblings");
        verBox.append(node("div", "cs-sbom-siblings-lbl", t(`동일 패키지 다른 설치 버전 (${item.siblingVersions.length}개)`, `Other installed versions (${item.siblingVersions.length})`)));
        const verList = node("div", "cs-sbom-siblings-list");
        item.siblingVersions.forEach((peer) => {
          const isCur = peer.key === item.key;
          const vBtn = node("button", `cs-sbom-sibling-chip${isCur ? " is-current" : ""}`, `${peer.version}${peer.vulnCount > 0 ? ` · CVE ${peer.vulnCount}` : ""}`);
          vBtn.type = "button";
          if (isCur) {
            vBtn.setAttribute("aria-current", "true");
          } else {
            vBtn.addEventListener("click", () => {
              const target = allItems.find((x) => x.key === peer.key);
              if (target) openDrawerFor(target, lastFocusedRow);
            });
          }
          verList.append(vBtn);
        });
        verBox.append(verList);
        idSec.append(verBox);
      }
      dBody.append(idSec);

      // Section 2: Associated Vulnerabilities (deduplicated)
      const vulnSec = node("section", "cs-sbom-dsec");
      const vulnHead = node("div", "cs-sbom-dsec-head");
      vulnHead.append(
        node("div", "cs-sbom-dsec-title", t("연관 취약점 (중복 제거)", "Associated Vulnerabilities")),
        node("span", "cs-sbom-micro-chip", `${item.vulnerabilityIds.length}${t("건", "")}`)
      );
      vulnSec.append(vulnHead);

      if (item.vulnerabilityIds.length > 0) {
        const CVE_PREVIEW_LIMIT = 4;
        let cveExpanded = false;
        const vHost = node("div", "cs-sbom-wl-list-host");
        const renderCves = () => {
          vHost.textContent = "";
          const visible = cveExpanded ? item.vulnerabilityIds : item.vulnerabilityIds.slice(0, CVE_PREVIEW_LIMIT);
          const vList = node("ul", "cs-sbom-cve-list");
          visible.forEach((cveId) => {
            const li = node("li", "cs-sbom-cve-row");
            const left = node("div", "cs-sbom-cve-id");
            const dot = node("span", "cs-sbom-dot is-warn");
            dot.setAttribute("aria-hidden", "true");
            left.append(dot, node("code", "", cveId));
            const act = node("button", "cs-ft-nav-btn", t("취약점 인박스에서 보기", "Open in inbox"));
            act.type = "button";
            act.addEventListener("click", () => {
              if (typeof opts.onInspectCve === "function") {
                closeDrawer();
                opts.onInspectCve(cveId, item);
              }
            });
            li.append(left, act);
            vList.append(li);
          });
          vHost.append(vList);
          if (item.vulnerabilityIds.length > CVE_PREVIEW_LIMIT) {
            const moreBtn = node(
              "button",
              "cs-sbom-wl-more",
              cveExpanded
                ? t(`접기 (상위 ${CVE_PREVIEW_LIMIT}건만 보기)`, `Show fewer (top ${CVE_PREVIEW_LIMIT})`)
                : t(`나머지 ${item.vulnerabilityIds.length - CVE_PREVIEW_LIMIT}건 취약점 모두 보기`, `Show all ${item.vulnerabilityIds.length} CVEs`)
            );
            moreBtn.type = "button";
            moreBtn.addEventListener("click", () => {
              cveExpanded = !cveExpanded;
              renderCves();
            });
            vHost.append(moreBtn);
          }
        };
        renderCves();
        vulnSec.append(vHost);
      } else {
        vulnSec.append(node("p", "cs-sbom-empty-note", t("이 패키지 버전에 보고된 CVE 취약점이 없습니다.", "No CVEs reported for this package version.")));
      }
      dBody.append(vulnSec);

      // Section 3: Deployed Azure Workloads (grouped by resource type + instant search + bounded initial list)
      const wlSec = node("section", "cs-sbom-dsec");
      const wlHead = node("div", "cs-sbom-dsec-head");
      wlHead.append(
        node("div", "cs-sbom-dsec-title", t("배포된 Azure 워크로드 역추적", "Deployed Azure Workloads")),
        node("span", "cs-sbom-micro-chip", `${item.workloads.length}${t("개", "")}`)
      );
      wlSec.append(wlHead);

      if (item.workloads.length === 0) {
        wlSec.append(node("p", "cs-sbom-empty-note", t("현재 실행 중인 Azure 워크로드에 매핑되지 않았습니다 (미배포 또는 코드 전용).", "Not mapped to any running Azure workload (code-only).")));
      } else {
        const groupCounts = new Map();
        item.workloads.forEach((w) => {
          groupCounts.set(w.groupKey, (groupCounts.get(w.groupKey) || 0) + 1);
        });

        const groupBar = node("div", "cs-sbom-wl-groups");
        const wlSearch = node("input", "cs-input cs-sbom-wl-search");
        wlSearch.type = "search";
        wlSearch.placeholder = t("워크로드 이름 또는 리소스 유형 검색...", "Filter workloads by name or type...");
        wlSearch.setAttribute("aria-label", t("배포 워크로드 필터", "Filter deployed workloads"));

        const wlListHost = node("div", "cs-sbom-wl-list-host");

        const renderWorkloads = () => {
          groupBar.textContent = "";
          const mkGroupBtn = (key, label, count) => {
            const b = node("button", `cs-sbom-wl-chip${state.drawerWorkloadGroup === key ? " is-active" : ""}`, `${label} ${count}`);
            b.type = "button";
            b.setAttribute("aria-pressed", String(state.drawerWorkloadGroup === key));
            b.addEventListener("click", () => {
              state.drawerWorkloadGroup = key;
              state.drawerWorkloadExpanded = false;
              renderWorkloads();
            });
            return b;
          };
          groupBar.append(mkGroupBtn("all", t("전체", "All"), item.workloads.length));
          Array.from(groupCounts.entries())
            .sort((a, b) => b[1] - a[1])
            .forEach(([gk, cnt]) => {
              groupBar.append(mkGroupBtn(gk, workloadGroupLabel(gk), cnt));
            });

          const q = state.drawerWorkloadQuery.trim().toLowerCase();
          const matched = item.workloads.filter((w) => {
            if (state.drawerWorkloadGroup !== "all" && w.groupKey !== state.drawerWorkloadGroup) return false;
            if (q && !`${w.name} ${w.kindLabel} ${w.rawKind}`.toLowerCase().includes(q)) return false;
            return true;
          });

          wlListHost.textContent = "";
          if (matched.length === 0) {
            wlListHost.append(node("p", "cs-sbom-empty-note", t("조건에 일치하는 워크로드가 없습니다.", "No workloads match this filter.")));
            return;
          }

          const limit = state.drawerWorkloadExpanded ? matched.length : 12;
          const ul = node("ul", "cs-sbom-wl-list");
          matched.slice(0, limit).forEach((w) => {
            const li = node("li", "cs-sbom-wl-row");
            const nameWrap = node("div", "cs-sbom-wl-name-wrap");
            nameWrap.append(
              node("span", "cs-sbom-wl-name", w.name),
              node("span", "cs-sbom-wl-kind", w.kindLabel)
            );
            const link = node("a", "cs-sbom-wl-link", t("온톨로지", "Ontology"));
            link.href = `/governance/ontology?item=${encodeURIComponent(w.name)}`;
            li.append(nameWrap, link);
            ul.append(li);
          });
          wlListHost.append(ul);

          if (matched.length > 12) {
            const moreBtn = node(
              "button",
              "cs-sbom-wl-more",
              state.drawerWorkloadExpanded
                ? t("접기 (상위 12개만 보기)", "Show fewer (top 12)")
                : t(`나머지 ${matched.length - 12}개 워크로드 모두 보기`, `Show all ${matched.length} workloads`)
            );
            moreBtn.type = "button";
            moreBtn.addEventListener("click", () => {
              state.drawerWorkloadExpanded = !state.drawerWorkloadExpanded;
              renderWorkloads();
            });
            wlListHost.append(moreBtn);
          }
        };

        wlSearch.addEventListener("input", () => {
          state.drawerWorkloadQuery = wlSearch.value;
          state.drawerWorkloadExpanded = false;
          renderWorkloads();
        });

        wlSec.append(groupBar, wlSearch, wlListHost);
        renderWorkloads();
      }
      dBody.append(wlSec);

      drawer.append(dBody);

      // Drawer Footer
      const dFoot = node("div", "cs-sbom-drawer-foot");
      dFoot.append(
        node("span", "", t("CycloneDX 1.5 기준 읽기 전용 역추적 결과입니다.", "Read-only CycloneDX 1.5 traceback view.")),
        node("span", "cs-wb-pill", t("조회 전용", "Read-only"))
      );
      drawer.append(dFoot);
    }

    function renderPager(totalRows, totalPages) {
      if (totalPages <= 1) return null;
      const bar = node("div", "cs-sbom-pager");
      const startIdx = (state.page - 1) * pageSize + 1;
      const endIdx = Math.min(totalRows, state.page * pageSize);
      bar.append(node("span", "cs-sbom-pager-info", t(`${startIdx}-${endIdx} / 총 ${totalRows}건`, `${startIdx}-${endIdx} of ${totalRows}`)));

      const nav = node("div", "cs-sbom-pager-nav");
      const prevBtn = node("button", "cs-sbom-page-btn", t("이전", "Prev"));
      prevBtn.type = "button";
      prevBtn.disabled = state.page <= 1;
      prevBtn.addEventListener("click", () => {
        if (state.page > 1) { state.page -= 1; renderBody(); }
      });
      nav.append(prevBtn);

      const maxButtons = 5;
      let first = Math.max(1, state.page - 2);
      const last = Math.min(totalPages, first + maxButtons - 1);
      first = Math.max(1, last - maxButtons + 1);
      for (let p = first; p <= last; p += 1) {
        const pb = node("button", `cs-sbom-page-btn${p === state.page ? " is-active" : ""}`, String(p));
        pb.type = "button";
        if (p === state.page) pb.setAttribute("aria-current", "page");
        pb.addEventListener("click", () => {
          state.page = p;
          renderBody();
        });
        nav.append(pb);
      }

      const nextBtn = node("button", "cs-sbom-page-btn", t("다음", "Next"));
      nextBtn.type = "button";
      nextBtn.disabled = state.page >= totalPages;
      nextBtn.addEventListener("click", () => {
        if (state.page < totalPages) { state.page += 1; renderBody(); }
      });
      nav.append(nextBtn);
      bar.append(nav);
      return bar;
    }

    function renderBody() {
      // Sync KPI active states
      Object.entries(kpiTiles).forEach(([id, btn]) => {
        const active = state.statusFilter === id;
        btn.classList.toggle("is-active", active);
        btn.setAttribute("aria-pressed", String(active));
      });

      // Sync dependency buttons
      depButtons.forEach((btn) => {
        const active = btn.getAttribute("data-sbom-dep") === state.depFilter;
        btn.classList.toggle("is-active", active);
        btn.setAttribute("aria-pressed", String(active));
      });

      const hasActiveFilter = Boolean(
        state.query
        || state.statusFilter !== "all"
        || state.depFilter !== "all"
        || state.ecosystem !== "all"
        || state.license !== "all"
        || state.sort !== "risk"
      );
      resetBtn.hidden = !hasActiveFilter;

      const filtered = getFilteredSorted();
      const totalPages = Math.max(1, Math.ceil(filtered.length / pageSize));
      if (state.page > totalPages) state.page = totalPages;
      const start = (state.page - 1) * pageSize;
      const pageItems = filtered.slice(start, start + pageSize);

      resultMeta.textContent = filtered.length === allItems.length
        ? t(`전체 ${filtered.length}건`, `${filtered.length} components`)
        : t(`필터 결과 ${filtered.length} / ${allItems.length}건`, `${filtered.length} of ${allItems.length} components`);

      tableHost.textContent = "";

      if (allItems.length === 0) {
        const empty = node("div", "cs-sbom-empty");
        empty.append(
          node("div", "cs-sbom-empty-title", t("수집된 SBOM 컴포넌트가 없습니다", "No SBOM components yet")),
          node("p", "cs-sbom-empty-desc", t("'저장소 · 스캔 이력' 탭에서 저장소 스캔을 실행하면 CycloneDX SBOM과 워크로드 역추적이 자동 적재됩니다.", "Run a scan from the Repositories tab to populate CycloneDX SBOM and workload traceback."))
        );
        tableHost.append(empty);
        return;
      }

      if (filtered.length === 0) {
        const empty = node("div", "cs-sbom-empty");
        empty.append(
          node("div", "cs-sbom-empty-title", t("조건에 일치하는 패키지가 없습니다", "No matching packages")),
          node("p", "cs-sbom-empty-desc", t("검색어나 상태·생태계·라이선스 필터를 완화해 보세요.", "Try relaxing your search query or facet filters."))
        );
        tableHost.append(empty);
        return;
      }

      const wrap = node("div", "cs-sbom-table-wrap");
      const table = node("table", "cs-sbom-table");
      const thead = node("thead", "");
      const headTr = node("tr", "");
      [
        [t("패키지", "Package"), "col-pkg"],
        [t("저장소 · 생태계", "Repo · Ecosystem"), "col-repo"],
        [t("라이선스", "License"), "col-lic"],
        [t("영향 상태 (VEX)", "VEX Status"), "col-vex"],
        [t("취약점 · 배포 범위", "CVEs · Blast Radius"), "col-impact"],
      ].forEach(([lbl, cls]) => {
        const th = node("th", cls, lbl);
        th.scope = "col";
        headTr.append(th);
      });
      thead.append(headTr);
      table.append(thead);

      const tbody = node("tbody", "");
      pageItems.forEach((it) => {
        const tr = node("tr", `cs-sbom-row${state.selectedKey === it.key ? " is-selected" : ""}`);
        tr.setAttribute("data-sbom-key", it.key);
        tr.setAttribute("tabindex", "0");
        tr.setAttribute("aria-selected", String(state.selectedKey === it.key));

        const activate = () => openDrawerFor(it, tr);
        tr.addEventListener("click", activate);
        tr.addEventListener("keydown", (ev) => {
          if (ev.key === "Enter" || ev.key === " ") {
            ev.preventDefault();
            activate();
          }
        });

        // Col 1: Package + Version + Direct/Transitive + Multi-version cue
        const tdPkg = node("td", "col-pkg");
        const pkgLine = node("div", "cs-sbom-pkg-line");
        pkgLine.append(
          node("span", "cs-sbom-pkg-name", it.name),
          node("span", "cs-sbom-ver-chip", it.version)
        );
        const pkgMeta = node("div", "cs-sbom-pkg-meta");
        pkgMeta.append(node("span", "cs-sbom-micro-chip", it.direct ? t("직접", "Direct") : t("전이", "Transitive")));
        if (it.multiVersion) {
          pkgMeta.append(node("span", "cs-sbom-micro-chip is-info", `${it.siblingVersions.length}${t("개 버전", " versions")}`));
        }
        tdPkg.append(pkgLine, pkgMeta);

        // Col 2: Repo · Ecosystem
        const tdRepo = node("td", "col-repo");
        const repoWrap = node("div", "cs-sbom-repo-cell");
        repoWrap.append(
          node("span", "cs-sbom-repo-name", it.repoId),
          node("span", "cs-sbom-micro-chip", it.ecosystem)
        );
        tdRepo.append(repoWrap);

        // Col 3: License
        const tdLic = node("td", "col-lic");
        const licChip = node(
          "span",
          `cs-sbom-lic-chip${it.licenseForbidden ? " is-danger" : it.licenseUnknown ? " is-muted" : ""}`,
          it.licenseLabel
        );
        tdLic.append(licChip);

        // Col 4: VEX Status
        const tdVex = node("td", "col-vex");
        const vexPill = node("span", `cs-sbom-status-pill is-${it.vexTone}`);
        const dot = node("span", `cs-sbom-dot is-${it.vexTone}`);
        dot.setAttribute("aria-hidden", "true");
        vexPill.append(dot, document.createTextNode(it.vexLabel));
        tdVex.append(vexPill);

        // Col 5: Deduplicated CVEs + Compact Workload count + Chevron cue
        const tdImpact = node("td", "col-impact");
        const impactRow = node("div", "cs-sbom-impact-cell");
        const chips = node("div", "cs-sbom-impact-chips");

        if (it.vulnerabilityIds.length > 0) {
          const primaryCve = it.vulnerabilityIds[0];
          const extra = it.vulnerabilityIds.length > 1 ? ` +${it.vulnerabilityIds.length - 1}` : "";
          chips.append(node("span", "cs-sbom-cve-pill", `${primaryCve}${extra}`));
        } else {
          chips.append(node("span", "cs-sbom-quiet-note", t("취약점 없음", "No CVEs")));
        }

        const wlChip = node(
          "span",
          `cs-sbom-wl-count${it.workloads.length > 0 ? "" : " is-none"}`,
          it.workloads.length > 0 ? t(`워크로드 ${it.workloads.length}개`, `${it.workloads.length} workloads`) : t("미배포", "Not deployed")
        );
        chips.append(wlChip);

        const chev = node("span", "cs-sbom-chev", "›");
        chev.setAttribute("aria-hidden", "true");
        impactRow.append(chips, chev);
        tdImpact.append(impactRow);

        tr.append(tdPkg, tdRepo, tdLic, tdVex, tdImpact);
        tbody.append(tr);
      });

      table.append(tbody);
      wrap.append(table);
      tableHost.append(wrap);

      const pager = renderPager(filtered.length, totalPages);
      if (pager) tableHost.append(pager);
    }

    renderBody();
    if (opts.initialSelectedKey) {
      const target = allItems.find((x) => x.key === opts.initialSelectedKey || x.purl === opts.initialSelectedKey);
      if (target) openDrawerFor(target, null);
    }
    return root;
  }

  window.fdaiCodeSecurityUI = {
    category,
    remediation,
    sourceViewer,
    diffViewer,
    reviewCommentCard,
    buildSuggestedChangeset,
    buildReviewExplanation,
    renderInlineProse,
    localizeWeakness,
    localizeFindingTitle,
    flowTimeline,
    normalizeSbomCatalog,
    parseWorkloadEntry,
    buildCycloneDxPayload,
    supplyChainWorkbench,
  };
})();
