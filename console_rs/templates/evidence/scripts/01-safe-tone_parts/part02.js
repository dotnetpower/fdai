// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

    function safeToggleFocusMode(triggerBtn) {
      var active = false;
      if (window.fdaiFocusMode && typeof window.fdaiFocusMode.toggle === "function") {
        try {
          var res = window.fdaiFocusMode.toggle();
          var rootEl = document.getElementById("fdaiShellRoot") || document.querySelector(".console-app");
          active = typeof res === "boolean" ? res : !!(rootEl && rootEl.getAttribute("data-focus-mode") === "1");
        } catch (_e) {
          window.__fdaiReportDiag?.("evidence", _e);
        }
      } else {
        var appEl = document.getElementById("fdaiShellRoot") || document.querySelector(".console-app");
        if (appEl) {
          active = appEl.getAttribute("data-focus-mode") !== "1";
          if (active) appEl.setAttribute("data-focus-mode", "1");
          else appEl.removeAttribute("data-focus-mode");
        }
      }
      if (triggerBtn) {
        triggerBtn.setAttribute("aria-pressed", String(active));
        triggerBtn.textContent = evTr(active ? "집중 모드 해제" : "집중 모드");
      }
      showToast(active ? "집중 모드를 활성화했습니다." : "집중 모드를 해제했습니다.");
      return active;
    }

    function safeAppendScratchpad(title, body, meta, triggerBtn) {
      var snap = Object.assign({
        domain: "evidence",
        title: String(title || "감사 · 이력 스냅샷"),
        body: String(body || ""),
        capturedAt: new Date().toISOString()
      }, meta || {});
      var handled = false;
      try {
        if (window.fdaiScratchpad && typeof window.fdaiScratchpad.appendSnapshot === "function") {
          window.fdaiScratchpad.appendSnapshot(snap);
          handled = true;
        }
      } catch (_e) {
        window.__fdaiReportDiag?.("evidence", _e);
      }
      if (!handled) {
        try {
          var sKey = "fdai-evidence-scratchpad-v1";
          var items = [];
          var prev = localStorage.getItem(sKey);
          if (prev) {
            var p = JSON.parse(prev);
            if (Array.isArray(p)) items = p;
          }
          items.unshift(snap);
          localStorage.setItem(sKey, JSON.stringify(items.slice(0, 40)));
        } catch (_e) {
          window.__fdaiReportDiag?.("evidence", _e);
        }
      }
      safePushActivity({
        panel: snap.panel || activeEvidencePanelId(),
        action: "scratchpad.append",
        title: snap.title
      });
      if (triggerBtn) flashButtonFeedback(triggerBtn, "추가됨 ✓", 1600);
      showToast("메모장에 스냅샷을 추가했습니다: " + snap.title);
    }

    function safeFormatBytes(bytes) {
      if (bytes === null || bytes === undefined || bytes === "") return "미측정";
      var num = Number(bytes);
      if (!Number.isFinite(num) || num < 0) return "미측정";
      if (typeof window.fdaiFormatBytes === "function") {
        try {
          var out = window.fdaiFormatBytes(num);
          if (out && typeof out === "string") return out;
        } catch (_e) {
          window.__fdaiReportDiag?.("evidence", _e);
        }
      }
      if (num < 1024) return Math.round(num) + " B";
      var units = ["KB", "MB", "GB", "TB"];
      var v = num / 1024;
      var uIdx = 0;
      while (v >= 1024 && uIdx < units.length - 1) {
        v /= 1024;
        uIdx += 1;
      }
      return v.toFixed(v >= 100 ? 0 : 1) + " " + units[uIdx];
    }

    function safeFormatNumber(n) {
      var num = Number(n);
      if (!Number.isFinite(num)) return "0";
      if (typeof window.fdaiFormatNumber === "function") {
        try {
          var out = window.fdaiFormatNumber(num);
          if (out && typeof out === "string") return out;
        } catch (_e) {
          window.__fdaiReportDiag?.("evidence", _e);
        }
      }
      return num.toLocaleString("ko-KR");
    }

    function safeAddChecklistItem(title, detail, meta, triggerBtn) {
      var item = Object.assign({
        id: "ev-chk-" + Date.now(),
        domain: "evidence",
        title: String(title || "감사 · 이력 점검 항목"),
        detail: String(detail || ""),
        done: false,
        createdAt: new Date().toISOString()
      }, meta || {});
      var handled = false;
      try {
        if (window.fdaiRunbookChecklist && typeof window.fdaiRunbookChecklist.add === "function") {
          window.fdaiRunbookChecklist.add(item);
          handled = true;
        }
      } catch (_e) {
        window.__fdaiReportDiag?.("evidence", _e);
      }
      if (!handled) {
        try {
          var key = "fdai-evidence-runbook-checklist-v1";
          var arr = [];
          var prev = localStorage.getItem(key);
          if (prev) {
            var parsed = JSON.parse(prev);
            if (Array.isArray(parsed)) arr = parsed;
          }
          arr.unshift(item);
          localStorage.setItem(key, JSON.stringify(arr.slice(0, 60)));
        } catch (_e) {
          window.__fdaiReportDiag?.("evidence", _e);
        }
      }
      safePushActivity({
        panel: item.panel || activeEvidencePanelId(),
        action: "checklist.add",
        title: item.title
      });
      if (triggerBtn) flashButtonFeedback(triggerBtn, "추가됨 ✓", 1600);
      showToast("운영 체크리스트에 추가했습니다: " + item.title);
    }

    function downloadBlob(filename, blob, msg) {
      try {
        var url = URL.createObjectURL(blob);
        var a = document.createElement("a");
        a.href = url;
        a.download = filename;
        a.rel = "noopener";
        a.style.display = "none";
        document.body.appendChild(a);
        a.click();
        a.remove();
        setTimeout(function () { URL.revokeObjectURL(url); }, 10000);
        showToast(msg);
        return true;
      } catch (err) {
        showToast("파일 다운로드에 실패했습니다: " + (err && err.message ? err.message : "브라우저 제한"));
        return false;
      }
    }

    function downloadText(filename, content, mime, msg) {
      var blob = new Blob([content], { type: mime });
      return downloadBlob(filename, blob, msg);
    }

    function asciiBytes(str) {
      var out = new Uint8Array(str.length);
      for (var i = 0; i < str.length; i++) {
        var code = str.charCodeAt(i);
        out[i] = code < 128 ? code : 63;
      }
      return out;
    }

    function base64ToUint8Array(b64) {
      var bin = atob(b64);
      var out = new Uint8Array(bin.length);
      for (var i = 0; i < bin.length; i++) {
        out[i] = bin.charCodeAt(i) & 0xff;
      }
      return out;
    }

    function encodeJpegPagesToPdf(pages, titleOrMeta, outlines) {
      var chunks = [];
      var offset = 0;
      function pushBytes(u8) {
        chunks.push(u8);
        offset += u8.length;
      }
      function pushStr(s) {
        pushBytes(asciiBytes(s));
      }
      function pdfUtf16Hex(str) {
        var s = String(str == null ? "" : str);
        var hex = "FEFF";
        for (var i = 0; i < s.length; i++) {
          hex += s.charCodeAt(i).toString(16).toUpperCase().padStart(4, "0");
        }
        return "<" + hex + ">";
      }
      function pdfDateNow() {
        var d = new Date();
        var pad = function (n) { return String(n).padStart(2, "0"); };
        return "D:" + d.getUTCFullYear() + pad(d.getUTCMonth() + 1) + pad(d.getUTCDate()) +
          pad(d.getUTCHours()) + pad(d.getUTCMinutes()) + pad(d.getUTCSeconds()) + "Z";
      }

      var metaObj = (titleOrMeta && typeof titleOrMeta === "object")
        ? titleOrMeta
        : { title: String(titleOrMeta || "FDAI Report") };
      var bmList = Array.isArray(outlines)
        ? outlines.filter(function (b) { return b && b.title && b.pageIndex >= 0 && b.pageIndex < pages.length; })
        : [];
      var n = pages.length;
      /* Object IDs:
         1: Catalog
         2: Pages
         3 + i*3: Page i
         4 + i*3: Content stream i
         5 + i*3: Image XObject i
         infoId: Info dict
         (optional) outlineRootId + outlineItemIds: clickable PDF Bookmarks
      */
      var infoId = 3 + n * 3;
      var hasOutlines = bmList.length > 0;
      var outlineRootId = hasOutlines ? (infoId + 1) : 0;
      var totalObjs = hasOutlines ? (outlineRootId + bmList.length) : infoId;
      var offsets = new Array(totalObjs + 1);

      pushStr("%PDF-1.4\n");
      pushBytes(new Uint8Array([0x25, 0xe2, 0xe3, 0xcf, 0xd3, 0x0a]));

      offsets[1] = offset;
      pushStr(
        "1 0 obj\n<< /Type /Catalog /Pages 2 0 R" +
        (hasOutlines ? (" /Outlines " + outlineRootId + " 0 R /PageMode /UseOutlines") : "") +
        " >>\nendobj\n"
      );

      var kids = [];
      for (var k = 0; k < n; k++) kids.push((3 + k * 3) + " 0 R");
      offsets[2] = offset;
      pushStr("2 0 obj\n<< /Type /Pages /Count " + n + " /Kids [ " + kids.join(" ") + " ] >>\nendobj\n");

      for (var i = 0; i < n; i++) {
        var pg = pages[i];
        var pageId = 3 + i * 3;
        var contentId = 4 + i * 3;
        var imgId = 5 + i * 3;
        var drawCmd = "q\n595.28 0 0 841.89 0 0 cm\n/Im0 Do\nQ\n";

        offsets[pageId] = offset;
        pushStr(
          pageId + " 0 obj\n" +
          "<< /Type /Page /Parent 2 0 R /MediaBox [0 0 595.28 841.89] " +
          "/Resources << /XObject << /Im0 " + imgId + " 0 R >> >> " +
          "/Contents " + contentId + " 0 R >>\nendobj\n"
        );

        offsets[contentId] = offset;
        pushStr(
          contentId + " 0 obj\n<< /Length " + drawCmd.length + " >>\nstream\n" +
          drawCmd +
          "endstream\nendobj\n"
        );

        offsets[imgId] = offset;
        pushStr(
          imgId + " 0 obj\n" +
          "<< /Type /XObject /Subtype /Image /Width " + pg.width + " /Height " + pg.height +
          " /ColorSpace /DeviceRGB /BitsPerComponent 8 /Filter /DCTDecode /Length " + pg.bytes.length +
          " >>\nstream\n"
        );
        pushBytes(pg.bytes);
        pushStr("\nendstream\nendobj\n");
      }

      offsets[infoId] = offset;
      pushStr(
        infoId + " 0 obj\n<< " +
        "/Title " + pdfUtf16Hex(metaObj.title || "FDAI Report") + " " +
        "/Subject " + pdfUtf16Hex(metaObj.subject || "FDAI Operations Assurance Report (Read-Only Projection)") + " " +
        "/Author " + pdfUtf16Hex(metaObj.author || "FDAI Autonomous Cloud Operations") + " " +
        "/Keywords " + pdfUtf16Hex(metaObj.keywords || "FDAI, Operations Assurance, Read-Only Projection, SHA-256") + " " +
        "/Creator " + pdfUtf16Hex("FDAI Console v1") + " " +
        "/Producer " + pdfUtf16Hex("FDAI Editorial PDF Exporter (300 DPI)") + " " +
        "/CreationDate (" + pdfDateNow() + ") " +
        ">>\nendobj\n"
      );

      if (hasOutlines) {
        var firstItemId = outlineRootId + 1;
        var lastItemId = outlineRootId + bmList.length;
        offsets[outlineRootId] = offset;
        pushStr(
          outlineRootId + " 0 obj\n<< /Type /Outlines /First " + firstItemId + " 0 R /Last " + lastItemId +
          " 0 R /Count " + bmList.length + " >>\nendobj\n"
        );
        for (var bi = 0; bi < bmList.length; bi++) {
          var bm = bmList[bi];
          var itemId = firstItemId + bi;
          var targetPageObjId = 3 + bm.pageIndex * 3;
          offsets[itemId] = offset;
          pushStr(
            itemId + " 0 obj\n<< /Title " + pdfUtf16Hex(bm.title) +
            " /Parent " + outlineRootId + " 0 R" +
            (bi > 0 ? (" /Prev " + (itemId - 1) + " 0 R") : "") +
            (bi < bmList.length - 1 ? (" /Next " + (itemId + 1) + " 0 R") : "") +
            " /Dest [" + targetPageObjId + " 0 R /Fit] >>\nendobj\n"
          );
        }
      }

      var xrefStart = offset;
      pushStr("xref\n0 " + (totalObjs + 1) + "\n");
      pushStr("0000000000 65535 f \n");
      for (var o = 1; o <= totalObjs; o++) {
        var offStr = String(offsets[o]).padStart(10, "0");
        pushStr(offStr + " 00000 n \n");
      }
      pushStr(
        "trailer\n<< /Size " + (totalObjs + 1) + " /Root 1 0 R /Info " + infoId + " 0 R >>\n" +
        "startxref\n" + xrefStart + "\n%%EOF\n"
      );

      var merged = new Uint8Array(offset);
      var pos = 0;
      for (var c = 0; c < chunks.length; c++) {
        merged.set(chunks[c], pos);
        pos += chunks[c].length;
      }
      return merged;
    }

    function truncateToWidth(ctx, text, maxWidth) {
      var s = evTr(String(text == null ? "" : text));
      if (!s || ctx.measureText(s).width <= maxWidth) return s;
      var lo = 0;
      var hi = s.length;
      while (lo < hi) {
        var mid = Math.ceil((lo + hi) / 2);
        if (ctx.measureText(s.slice(0, mid)).width <= maxWidth) {
          lo = mid;
        } else {
          hi = mid - 1;
        }
      }
      var fitted = s.slice(0, Math.max(1, lo)).trimEnd();
      return fitted || s.slice(0, 1);
    }

    var PDF_HANGUL_RE = /[\uAC00-\uD7A3]/;
    function isPdfEn() {
      return !!(window.fdaiV1I18n && typeof window.fdaiV1I18n.isEn === "function" && window.fdaiV1I18n.isEn());
    }
    function pdfT(raw) {
      var s = String(raw == null ? "" : raw);
      if (!s || !isPdfEn() || !PDF_HANGUL_RE.test(s)) return s;
      var out = evTr(s);
      if (!PDF_HANGUL_RE.test(out)) return out;
      if (out.indexOf("\n") !== -1) {
        out = out.split("\n").map(function (ln) { return pdfT(ln); }).join("\n");
        if (!PDF_HANGUL_RE.test(out)) return out;
      }
      var seps = ["   ·   ", "  ·  ", " · ", " / "];
      for (var si = 0; si < seps.length; si++) {
        var sep = seps[si];
        if (out.indexOf(sep) !== -1) {
          var parts = out.split(sep).map(function (seg) {
            var trimmed = seg.trim();
            if (!trimmed || !PDF_HANGUL_RE.test(trimmed)) return seg;
            var trSeg = evTr(trimmed);
            if (PDF_HANGUL_RE.test(trSeg) && trSeg.indexOf(" / ") !== -1 && sep !== " / ") {
              trSeg = trSeg.split(" / ").map(function (sub) {
                var st = sub.trim();
                return st && PDF_HANGUL_RE.test(st) ? evTr(st) : sub;
              }).join(" / ");
            }
            return trSeg;
          });
          var joined = parts.join(sep);
          if (joined !== out) {
            out = evTr(joined);
            if (!PDF_HANGUL_RE.test(out)) return out;
          }
        }
      }
      return evTr(out);
    }

    function wrapCanvasLines(ctx, text, maxWidth) {
      var raw = pdfT(String(text == null ? "" : text));
      if (!raw) return [""];
      var lines = [];
      function pushBrokenToken(tokenStr) {
        var chunk = "";
        for (var i = 0; i < tokenStr.length; i++) {
          var ch = tokenStr.charAt(i);
          if (chunk && ctx.measureText(chunk + ch).width > maxWidth) {
            lines.push(chunk);
            chunk = ch;
          } else {
            chunk += ch;
          }
        }
        return chunk;
      }
      raw.split(/\r?\n/).forEach(function (para) {
        if (!para) { lines.push(""); return; }
        var tokens = para.split(/(\s+)/);
        var cur = "";
        tokens.forEach(function (tok) {
          if (!tok) return;
          var candidate = cur + tok;
          if (ctx.measureText(candidate).width > maxWidth) {
            if (cur) {
              lines.push(cur.trimEnd());
              cur = "";
            }
            var cleanTok = tok.trimStart();
            if (!cleanTok) return;
            if (ctx.measureText(cleanTok).width <= maxWidth) {
              cur = cleanTok;
            } else {
              cur = pushBrokenToken(cleanTok);
            }
          } else {
            cur = candidate;
          }
        });
        if (cur.trim()) lines.push(cur.trimEnd());
      });
      return lines.length ? lines : [""];
    }

    var _fdaiLogoCachePromise = null;
    function loadFdaiBrandLogoImage() {
      if (_fdaiLogoCachePromise) return _fdaiLogoCachePromise;
      _fdaiLogoCachePromise = new Promise(function (resolve) {
        var img = new Image();
        var done = false;
        var timer = setTimeout(function () {
          if (!done) { done = true; resolve(null); }
        }, 1200);
        img.onload = function () {
          if (!done) { done = true; clearTimeout(timer); resolve(img); }
        };
        img.onerror = function () {
          if (!done) { done = true; clearTimeout(timer); resolve(null); }
        };
        img.src = "/brand/fdai-logo.png";
      });
      return _fdaiLogoCachePromise;
    }

    function buildReportPdfBlob(rep, contentHash, logoImg, opts) {
      opts = opts || {};
      var pdfVariant = opts.variant === "detailed" ? "detailed" : "executive";
      var detailedData = opts.detailedData || null;
      var SCALE = 2; /* 300 DPI A4 backing store (2480x3508) with 1240x1754 logical Swiss grid */
      var W = 1240;
      var H = 1754;
      var M = 104; /* ~17.6mm editorial A4 frame margin */
      var CW = W - M * 2; /* 1032px -> exact 12-column Swiss grid (86px/col) */
      var FOOTER_H = 74;
      var FONT_SANS = '"Pretendard", "Noto Sans KR", "Apple SD Gothic Neo", "Malgun Gothic", sans-serif';
      var FONT_SERIF = '"Noto Serif KR", "Source Han Serif KR", "Batang", Georgia, serif';
      var FONT_MONO = '"JetBrains Mono", "Consolas", "D2Coding", monospace';

      function fmtPdfDateTime(iso, withSeconds) {
        var dt = parseIsoDateSafe(iso);
        if (!dt) return iso ? String(iso) : "미측정";
        var pad = function (n) { return String(n).padStart(2, "0"); };
        var dStr = dt.getFullYear() + "." + pad(dt.getMonth() + 1) + "." + pad(dt.getDate());
        var tStr = pad(dt.getHours()) + ":" + pad(dt.getMinutes()) + (withSeconds ? (":" + pad(dt.getSeconds())) : "");
        return dStr + " " + tStr + " KST";
      }
      function fmtPdfDateShort(iso) {
        var dt = parseIsoDateSafe(iso);
        if (!dt) return iso ? String(iso) : "-";
        var pad = function (n) { return String(n).padStart(2, "0"); };
        return dt.getFullYear() + "." + pad(dt.getMonth() + 1) + "." + pad(dt.getDate()) + " " + pad(dt.getHours()) + ":" + pad(dt.getMinutes());
      }
      function fmtInlineNumbersKo(text) {
        return String(text == null ? "" : text).replace(/(^|[^\w#.-])(\d{4,})(?=(?:개|건|회|명|원|초|분|시간|%|\s*\/|\s|$|[^\dA-Za-z]))/g, function (full, pre, digits) {
          var n = Number(digits);
          if (!Number.isFinite(n)) return full;
          if (n >= 2020 && n <= 2039 && pre === "") return full;
          return pre + n.toLocaleString("ko-KR");
        });
      }
      function humanizePdfTechText(text) {
        var s = String(text == null ? "" : text);
        s = s.replace(/aks[\s._-]+outbound[\s._-]+connector[\s._-]+private[\s._-]+cluster[\s._-]+observer/gi, "AKS 아웃바운드 커넥터 비공개 클러스터 관측기");
        s = s.replace(/\s*\(침묵은 승인이 아니므로 명시적 승인\/반려 필요\)/g, "*");
        s = s.replace(/지정 필요\s*\(([^)]+)\)/g, "$1 (미지정)");
        return fmtInlineNumbersKo(s);
      }
      function humanizePdfAgentOwner(owner) {
        var roleMap = {
          Saga: "Saga · 운영 이력",
          Odin: "Odin · 자율 통제",
          Var: "Var · 위험 평가",
          Heimdall: "Heimdall · 장애 탐지",
          Mimir: "Mimir · 원인 분석",
          Forseti: "Forseti · 보안 정책",
          Bragi: "Bragi · 알림 전달",
          Muninn: "Muninn · 온톨로지",
          Thor: "Thor · 안전 실행",
          Vidar: "Vidar · 효과 검증",
          Njord: "Njord · 비용 거버넌스"
        };
        return String(owner || "-").split(/\s*·\s*/).map(function (part) {
          var k = part.trim();
          return roleMap[k] || k;
        }).join(" / ");
      }
