// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

    /* ---- web pages that FDAI opened and kept a record of. The page itself is never shown. ---- */
    const WB_FOUND = { present: ["숨은 지시문 발견", "Hidden instructions found"], clear: ["발견 없음", "Nothing found"] };
    const WB_KEEP = {
      retained: { name: ["보관 중", "Kept"], tone: "neutral" },
      expiring: { name: ["7일 안에 삭제", "Deleted within 7 days"], tone: "neutral" },
      expired_pending_purge: { name: ["삭제 대기", "To be deleted"], tone: "neutral" },
      held: { name: ["삭제 중지", "Deletion on hold"], tone: "human" },
    };
    const wb = { q: "", found: "all", keep: "all", page: 1 };
    const wbHost = (url) => { try { return new URL(url).host; } catch (_e) { return String(url || ""); } };
    const wbPath = (url) => { try { const u = new URL(url); return decodeURI(`${u.pathname}${u.search}`).replace(/^\/$/, ""); } catch (_e) { return ""; } };
    function wbRowOf(a) {
      const left = Date.parse(a.expires_at) - Date.now();
      return {
        id: String(a.artifact_id), raw: a, host: wbHost(a.canonical_source_url), path: wbPath(a.canonical_source_url), from: a.canonical_source_url || "", to: a.canonical_final_url || a.canonical_source_url || "",
        found: Number(a.injection_count) > 0 ? "present" : "clear", hits: Number(a.injection_count) || 0,
        keep: a.legal_hold ? "held" : left <= 0 ? "expired_pending_purge" : left <= 7 * 864e5 ? "expiring" : "retained",
        failed: String(a.failure_reason || a.error_reason || a.capture_error || a.withheld_reason || "").trim(),
        parts: [[gcTx("화면 구조", "Page structure"), a.snapshot_hash], [gcTx("보이는 글", "Visible text"), a.text_hash], [gcTx("화면 사진", "Screenshot"), a.screenshot_hash]],
      };
    }
    const wbScreen = gcScreen({
      id: "browser-evidence",
      url: () => "/api/v1/evidence/browser-evidence?limit=100",
      usable: (body) => (Array.isArray(body.data?.items) ? body.data : null),
      restore() {
        wb.q = rcParam("q") || rcParam("search");
        rcPick(wb, "found", Object.keys(WB_FOUND), "finding");
        rcPick(wb, "keep", Object.keys(WB_KEEP), "retention");
        wb.page = 1;
      },
      draw: wbDraw,
      openLinked: (id) => wbOpen(id),
    });
    wbScreen.ask = () => gcTx("FDAI가 외부 웹 페이지를 수집할 때 어떤 보호를 적용하는지 설명해 줘.", "Explain how FDAI protects itself when it collects external web pages.");
    const wbRows = () => (wbScreen.state.data?.items || []).filter((a) => a?.artifact_id).map(wbRowOf);
    const wbShown = (skip) => wbRows().filter((r) => ["found", "keep"].every((key) => key === skip || wb[key] === "all" || r[key] === wb[key]) && rcHas(wb.q.trim(), r.from, r.to, r.id, r.raw.policy_id, r.raw.content_digest));
    function wbChoose(patch) {
      Object.assign(wb, patch, { page: 1 });
      const set = (v) => (v === "all" ? null : v);
      window.FdaiUrlState?.set({ finding: set(wb.found), retention: set(wb.keep), q: wb.q.trim() || null, search: null }, { push: true });
      gcDraw(wbScreen);
    }

    function wbOpen(rawId, trigger) {
      const row = wbRows().find((r) => r.id === rcBareId(rawId));
      if (!row) return false;
      const a = row.raw;
      const moved = row.to && row.to !== row.from;
      const seq = String(a.chain_of_custody_audit_ref || "").match(/#?(\d+)$/)?.[1] || "";
      return window.FdaiParts.drawer.open({
        id: row.id,
        title: row.host || gcTx("주소를 모르는 웹 페이지", "Web page without an address"),
        badge: row.failed ? { text: gcTx("수집 실패", "Not collected"), tone: "sre" } : row.hits ? { text: gcT(WB_FOUND.present), tone: "human" } : { text: gcTx("수집함", "Collected"), tone: "neutral" },
        meta: row.path,
        summary: [
          row.failed ? gcTx("웹 페이지를 수집하지 못했습니다.", "The page could not be collected.") : row.hits ? gcTx(`이 페이지에 AI를 속이려는 문장이 ${gcNum(row.hits)}개 있었습니다. FDAI는 웹 페이지의 글을 지시로 따르지 않습니다.`, `This page holds ${gcNum(row.hits)} text${row.hits === 1 ? "" : "s"} meant to trick an AI. FDAI never takes the text of a page as an instruction.`) : gcTx("수집한 페이지에서 AI를 속이려는 문장은 찾지 못했습니다.", "No text meant to trick an AI was found on this page."),
          a.legal_hold ? gcTx("보관 기한이 지나도 삭제하지 않도록 지정한 기록입니다.", "This record is kept even after its end date.") : "",
        ],
        facts: [
          [gcTx("연 주소", "Opened address"), row.from, gcTx("기록이 없습니다", "Not recorded")],
          [gcTx("도착한 주소", "Final address"), moved ? row.to : gcTx("같은 주소", "The same address")],
          [gcTx("수집한 때", "Collected at"), gcWhen(a.captured_at), gcTx("기록이 없습니다", "Not recorded")],
          [gcTx("보관 기한", "Kept until"), a.legal_hold ? gcTx("해제할 때까지", "Until the hold is released") : gcWhen(a.expires_at), gcTx("기록이 없습니다", "Not recorded")],
          [gcTx("가린 민감정보", "Masked sensitive values"), gcTx(`${gcNum(a.redaction_count)}건`, gcNum(a.redaction_count))],
          row.failed ? [gcTx("실패한 이유", "Reason"), row.failed] : [gcTx("숨은 지시문", "Hidden instructions"), row.hits ? gcTx(`${gcNum(row.hits)}건`, gcNum(row.hits)) : gcT(WB_FOUND.clear)],
        ],
        sections: [
          { title: gcTx("바뀌지 않았는지 확인할 지문", "Fingerprints that show later changes"), list: row.parts.map(([name, hash]) => ({ name, badge: { text: hash ? gcTx("저장됨", "Stored") : gcTx("없음", "Not stored"), tone: hash ? "live" : "neutral" } })) },
          { title: gcTx("수집한 원문", "The page itself"), text: gcTx("원문과 스크립트는 안전을 위해 콘솔에 보여 주지 않습니다. 주소와 지문만 남깁니다.", "For safety the Console never shows the page or its scripts, only the address and the fingerprints.") },
          { title: gcTx("남기기", "Keep"), node: gcEl("div", { className: "fp-toolbar" },
            gcButton(gcTx("지문 복사", "Copy the fingerprint"), (btn) => copyText(String(a.content_digest || a.screenshot_hash || ""), gcTx("지문을 복사했습니다.", "The fingerprint is copied."), btn), { id: "evBeCopyHash", ...gcCopyAttr }),
            gcButton(gcTx("체크리스트에 추가", "Add to checklist"), (btn) => gcPage.todo(gcTx(`웹 수집 확인: ${row.host}`, `Check the collected page: ${row.host}`), { panel: "browser-evidence", artifact_id: row.id, detail: row.failed || gcT(WB_FOUND[row.found]) }, btn), { id: "evBeAddChecklist" })) },
        ],
        next: {
          text: row.hits ? gcTx("이 주소를 계속 참고해도 되는지 확인하세요.", "Check whether this address should still be used.") : gcTx("할 일은 없습니다.", "Nothing needs to be done."),
          links: gcLinks({ panel: "audit", label: gcTx("관련 운영 이력 보기", "Show the related history"), href: seq ? buildPanelItemUrl("audit", `audit:${seq}`) : buildPanelItemUrl("audit", "") }),
        },
        refs: [[gcTx("기록 ID", "Record ID"), row.id], [gcTx("수집 정책", "Policy"), a.policy_id ? `${a.policy_id} v${a.policy_version}` : ""], [gcTx("내용 지문", "Content fingerprint"), a.content_digest], ...row.parts.map(([name, hash]) => [name, hash]), [gcTx("감사 기록", "Audit record"), a.chain_of_custody_audit_ref], [gcTx("보관 지정 번호", "Hold reference"), a.legal_hold_ref], [gcTx("브라우저", "Browser"), a.browser_version], [gcTx("수집한 영역 수", "Collected areas"), a.selector_count ? String(a.selector_count) : ""]],
        context: { source_domain: "evidence", source_panel: "browser-evidence", entity_kind: "panel", entity_id: "browser-evidence" },
      }, trigger);
    }

    function wbDraw(st) {
      const parts = window.FdaiParts;
      const host = wbScreen.host();
      const wait = gcWaiting(wbScreen, st, gcTx("웹 수집 기록을 불러오지 못했습니다", "The collected pages could not be read"));
      if (wait) { host.replaceChildren(wait); return; }
      const all = wbRows();
      const tally = (key) => (value) => wbShown(key).filter((r) => r[key] === value).length;
      const list = rcListCard({
        title: gcTx("수집한 웹 페이지", "Collected web pages"),
        end: gcMore([{ id: "evBeExportJsonl", label: gcTx("목록 JSONL 내려받기", "Download the list as JSONL"), surface: "download", run: (btn) => { const rows = wbShown(); safeExportJsonl(rows.map((r) => ({ artifact_id: r.id, source: r.from, final: r.to, policy: r.raw.policy_id, captured_at: r.raw.captured_at, expires_at: r.raw.expires_at, legal_hold: Boolean(r.raw.legal_hold), hidden_instructions: r.hits, redactions: r.raw.redaction_count, content_digest: r.raw.content_digest, failure_reason: r.failed || null })), "browser-evidence-artifacts.jsonl", gcTx(`${rows.length}건을 내려받았습니다.`, `${rows.length} records downloaded.`), btn); } }]),
        tools: [
          gcSearch({ id: "evBeSearch", label: gcTx("웹 수집 기록 검색", "Search the collected pages"), placeholder: gcTx("주소, 정책, ID 검색", "Search address, policy or ID"), value: wb.q, onInput: (q) => { wb.q = q; wb.page = 1; window.FdaiUrlState?.set({ q: q.trim() || null, search: null }); list.refresh(); } }),
          gcSelect({ id: "evBeRetention", label: gcTx("보관 상태 필터", "Filter by retention"), value: wb.keep, options: rcOptions(gcTx("보관 상태 전체", "Any retention"), WB_KEEP, tally("keep")), onChange: (keep) => wbChoose({ keep }) }),
        ],
        chips: () => [parts.chips({ label: gcTx("숨은 지시문", "Hidden instructions"), active: wb.found, onChange: (found) => wbChoose({ found }), items: [{ key: "all", label: gcTx("전체", "All"), count: wbShown("found").length }, ...Object.entries(WB_FOUND).map(([key, name]) => ({ key, label: gcT(name), count: tally("found")(key) }))] })],
        draw() {
          const rows = wbShown();
          wb.page = gcPageIn(wb.page, rows.length);
          if (!all.length) return { count: gcTx("0건", "0"), body: [parts.state("empty", { title: gcTx("수집한 웹 페이지가 없습니다", "No web page was collected"), text: gcTx("지금 버전의 FDAI는 조사 중에 외부 웹 페이지를 열어 저장하지 않습니다. 이 기능이 켜지면 연 주소와 발견한 내용이 여기에 남습니다.", "This version of FDAI does not open and keep external web pages. Once it does, the addresses and what was found are listed here.") })] };
          if (!rows.length) return { count: rcCount(0, all.length), body: [rcNothing(gcTx("조건에 맞는 기록이 없습니다", "No record matches"), () => wbChoose({ q: "", found: "all", keep: "all" }))] };
          const table = gcTable({
            id: "evBeTable",
            label: gcTx("수집한 웹 페이지 목록", "Collected web pages"),
            columns: [gcTx("웹 페이지", "Web page"), gcTx("숨은 지시문", "Hidden instructions"), gcTx("보관", "Retention"), gcTx("수집한 때", "Collected at")],
            rows: gcSlice(rows, wb.page).map((r) => ({
              id: r.id,
              open: (node) => wbOpen(r.id, node),
              cells: [
                gcNameCell(r.host, r.path),
                r.failed ? parts.badge(gcTx("수집 실패", "Not collected"), "sre") : r.hits ? parts.badge(gcTx(`${gcNum(r.hits)}건 발견`, `${gcNum(r.hits)} found`), "human") : gcT(WB_FOUND.clear),
                r.keep === "retained" ? gcT(WB_KEEP.retained.name) : parts.badge(gcT(WB_KEEP[r.keep].name), WB_KEEP[r.keep].tone),
                gcEl("time", null, gcShort(r.raw.captured_at)),
              ],
            })),
          });
          return { count: rcCount(rows.length, all.length), body: [table, gcPager(rows.length, wb.page, (p) => { wb.page = p; list.refresh(); })] };
        },
        note: all.length >= 100 ? gcTx("최근 100건까지 보입니다.", "The latest 100 are listed.") : "",
      });
      host.replaceChildren(list.card);
    }
