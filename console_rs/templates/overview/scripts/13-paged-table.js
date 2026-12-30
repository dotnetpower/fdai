// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

      /* ---------------- TABLE THAT HOLDS THE WHOLE LIST ---------------- */
      // <ov-paged-table>
      /** Order of two cell values. Unknown values come last in both directions. */
      function ovCompareCells(a, b, dir) {
        const none = (v) => v === null || v === undefined || v === "";
        if (none(a) || none(b)) return Number(none(a)) - Number(none(b));
        const cmp = typeof a === "number" && typeof b === "number" ? a - b : String(a).localeCompare(String(b), undefined, { numeric: true });
        return dir === "ascending" ? cmp : -cmp;
      }
      // </ov-paged-table>

      /**
       * Rows of a table that sorts and searches its whole list and draws it page by page.
       * columns: [{ key, value(row), cell(row) }] in the order of the table head. `cell` returns text or a node.
       */
      function ovPagedTable({ tableId, columns, open, rowAttrs, pickerKey, page = 50 }) {
        const st = { rows: [], shown: page, empty: "", bound: false, sort: null, picker: null, sig: "" };
        const draw = () => {
          const table = document.getElementById(tableId);
          if (!table) return;
          if (!st.bound) {
            st.bound = true;
            table.addEventListener("fdai:sort", (ev) => {
              ev.preventDefault();
              st.sort = { key: ev.detail.key, dir: ev.detail.dir };
              draw();
            });
            window.fdaiV1Table?.initSortable(table);
            const tools = table.closest(".fp-card")?.querySelector(".ov-table-tools");
            if (pickerKey && tools) st.picker = window.fdaiAttachColumnPicker?.(table, pickerKey, tools);
          }
          const by = st.sort && columns.find((c) => c.key === st.sort.key);
          const rows = by ? [...st.rows].sort((a, b) => ovCompareCells(by.value(a), by.value(b), st.sort.dir)) : st.rows;
          const body = rows.slice(0, st.shown).map((row) => {
            const tr = document.createElement("tr");
            columns.forEach((c) => {
              const out = c.cell(row);
              const td = createEl("td", c.cls || "");
              td.append(...[].concat(out).map((v) => (v instanceof Node ? v : document.createTextNode(String(v ?? "")))));
              tr.append(td);
            });
            Object.entries(rowAttrs ? rowAttrs(row) : {}).forEach(([k, v]) => tr.setAttribute(k, v));
            window.FdaiParts.drawer.bindRow(tr, () => open(row, tr));
            return tr;
          });
          const wide = (node) => {
            const tr = createEl("tr", "empty-row");
            const td = document.createElement("td");
            td.colSpan = columns.length;
            td.append(node);
            tr.append(td);
            return tr;
          };
          if (!rows.length) body.push(wide(document.createTextNode(st.empty)));
          const left = rows.length - st.shown;
          if (left > 0) {
            const more = createEl("button", "fp-more", window.FdaiParts.tx(`${Math.min(page, left)}건 더 보기 (남은 ${left.toLocaleString()}건)`, `Show ${Math.min(page, left)} more (${left.toLocaleString()} left)`));
            more.type = "button";
            more.addEventListener("click", () => {
              const at = st.shown;
              st.shown += page;
              draw();
              table.tBodies[0].rows[at]?.focus();
            });
            body.push(wide(more));
          }
          table.tBodies[0].replaceChildren(...body);
          st.picker?.syncCols();
          table.querySelectorAll("td[colspan]").forEach((td) => { td.style.display = ""; });
        };
        return {
          set(rows, empty) {
            // A refresh with the same content keeps the rows, so a click or the focus is not lost.
            const sig = JSON.stringify([rows, empty, document.documentElement.lang]);
            if (sig === st.sig) return;
            st.sig = sig;
            if (rows.length !== st.rows.length) st.shown = page;
            st.rows = rows;
            st.empty = empty;
            draw();
          },
        };
      }

      /** Runs `draw` once the shared parts are there. They load after this script. */
      function ovWithParts(draw) {
        if (window.FdaiParts) draw();
        else document.addEventListener("DOMContentLoaded", draw, { once: true });
      }

      /** Saves rows as a CSV file and returns its text. */
      function ovSaveCsv(rows, filename) {
        const csv = `\uFEFF${rows.map((row) => row.map(csvSafeCell).join(",")).join("\n")}`;
        const url = URL.createObjectURL(new Blob([csv], { type: "text/csv;charset=utf-8" }));
        const a = document.createElement("a");
        a.href = url;
        a.download = filename;
        a.click();
        setTimeout(() => URL.revokeObjectURL(url), 1000);
        return csv;
      }
