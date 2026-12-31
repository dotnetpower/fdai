// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

    /* ---------------- SCHEDULED REPORT EMAIL DELIVERY (SRP MODULE) ---------------- */
    (function () {
      var section = document.getElementById("evRepScheduleSection");
      if (!section) return;

      var toggleBtn = document.getElementById("evRepScheduleToggle");
      var form = document.getElementById("evRepSchedForm");
      var transportBadge = document.getElementById("evRepSchedTransportBadge");
      var transportHint = document.getElementById("evRepSchedTransportHint");
      var acsBanner = document.getElementById("evRepSchedAcsBanner");
      var acsTitle = document.getElementById("evRepSchedAcsTitle");
      var acsSub = document.getElementById("evRepSchedAcsSub");
      var acsActivateBtn = document.getElementById("evRepSchedAcsActivateBtn");
      var mailSettingsLink = document.getElementById("evRepSchedMailSettingsLink");
      var autoNameValEl = document.getElementById("evRepSchedAutoNameVal");
      var listBody = document.getElementById("evRepSchedTableBody");
      var runsBody = document.getElementById("evRepSchedRunsBody");
      var feedbackEl = document.getElementById("evRepSchedFeedback");
      var cadenceSel = document.getElementById("evRepSchedCadence");
      var weekdayWrap = document.getElementById("evRepSchedWeekdayWrap");
      var domWrap = document.getElementById("evRepSchedDomWrap");
      var reportSel = document.getElementById("evRepSchedReportId");
      var submitBtn = document.getElementById("evRepSchedSubmitBtn");
      var refreshBtn = document.getElementById("evRepSchedRefreshBtn");

      var schedBusy = false;
      var acsBusy = false;
      var lastRuns = [];
      var lastItems = null;

      function tr(ko, en) {
        if (window.fdaiV1I18n && typeof window.fdaiV1I18n.t === "function") {
          return window.fdaiV1I18n.t(ko, en);
        }
        return ko;
      }

      function setFeedback(tone, msg) {
        if (!feedbackEl) return;
        feedbackEl.hidden = !msg;
        feedbackEl.className = "ev-pdf-status-bar " + (tone ? "is-" + tone : "");
        feedbackEl.textContent = msg || "";
      }

      /** Why a schedule was not saved, sent or deleted, in words a person can act on. */
      function whyNot(status, body) {
        var code = String((body && body.error) || "");
        if (status === 401) return tr("로그인한 사람을 확인할 수 없습니다. 다시 로그인하세요.", "Your sign-in could not be confirmed. Sign in again.");
        if (status === 403) return tr("승인 권한이 있어야 합니다. 소유자에게 요청하세요.", "This needs approval rights. Ask an owner of the Console.");
        if (code === "invalid_recipient_email" || code === "invalid_recipient") return tr("수신자 이메일 주소를 확인하세요.", "Check the recipient email addresses.");
        if (code === "too_many_recipients") return tr("수신자는 20명까지 넣을 수 있습니다.", "At most 20 recipients are possible.");
        if (code === "schedule_limit_reached") return tr("일정을 더 만들 수 없습니다. 쓰지 않는 일정을 지우세요.", "No more schedules are possible. Delete one you do not use.");
        if (code === "schedule_not_found") return tr("이미 지워진 일정입니다. 새로고침하세요.", "This schedule is already gone. Refresh the list.");
        return tr("잠시 후 다시 시도해 주세요.", "Try again shortly.");
      }
      /** Answers like fetch, but a refusal carries its reason. */
      function asked(resp) {
        return resp.json().catch(function () { return null; }).then(function (body) {
          return { ok: resp.ok && !(body && body.ok === false), status: resp.status, body: body || {} };
        });
      }

      /* PowerPoint and hidden names exist for the operations report only. */
      function isOperationsReport() {
        return Boolean(reportSel) && reportSel.value === "operations-security-live";
      }
      function wantsPptx() {
        return isOperationsReport() && Boolean((document.getElementById("evRepSchedAttPptx") || {}).checked);
      }
      function syncReportFields() {
        ["evRepSchedPptxWrap", "evRepSchedHideWrap"].forEach(function (id) {
          var wrap = document.getElementById(id);
          if (wrap) wrap.hidden = !isOperationsReport();
        });
        updateAutoNamePreview();
        syncOutsideHint();
      }

      /* A report with names that leaves the company is worth a second look. It is a hint and stops nothing. */
      var ownDomain = null;
      function domainOf(address) {
        var parts = String(address || "").trim().toLowerCase().split("@");
        return parts.length === 2 && parts[0] && parts[1].indexOf(".") > 0 ? parts[1] : "";
      }
      function askOwnDomain() {
        if (ownDomain === null) {
          ownDomain = fetch("/api/v1/auth/self", { credentials: "same-origin", headers: { Accept: "application/json" } })
            .then(function (resp) { return resp.ok ? resp.json() : null; })
            .then(function (self) { return domainOf(self && self.principal && self.principal.username); })
            .catch(function () { ownDomain = null; return ""; });
        }
        return ownDomain;
      }
      function outsideDomains(raw, own) {
        var seen = {};
        String(raw || "").split(/[,;\n]+/).map(domainOf).forEach(function (d) {
          if (own && d && d !== own && !d.endsWith("." + own)) seen[d] = true;
        });
        return Object.keys(seen);
      }
      function syncOutsideHint() {
        var hint = document.getElementById("evRepSchedOutsideHint");
        var hide = document.getElementById("evRepSchedHideNames");
        var field = document.getElementById("evRepSchedRecipients");
        if (!hint || !hide || !field) return;
        var raw = field.value;
        if (!isOperationsReport() || hide.checked || raw.indexOf("@") < 0) { hint.hidden = true; return; }
        askOwnDomain().then(function (own) {
          if (field.value !== raw || hide.checked || !isOperationsReport()) return;
          var others = outsideDomains(raw, own);
          hint.hidden = !others.length;
          if (others.length) hint.textContent = tr(
            "내 메일과 도메인이 다른 수신자가 있습니다(" + others.join(", ") + "). 회사 밖으로 보낸다면 위의 '이름 가림'을 켜는 것이 좋습니다. 켜지 않아도 등록할 수 있습니다.",
            "Some recipients use another mail domain than you (" + others.join(", ") + "). If the report leaves your company, consider turning on 'Names hidden' above. You can register the schedule without it."
          );
        });
      }

      function computeAutoScheduleName() {
        var repId = (reportSel && reportSel.value) || "security-posture-live";
        var winVal = (document.getElementById("evRepSchedWindow") || {}).value || "7d";
        var langVal = (document.getElementById("evRepSchedLang") || {}).value || "ko";
        var cadVal = (cadenceSel && cadenceSel.value) || "weekly";
        var wdVal = Number((document.getElementById("evRepSchedWeekday") || {}).value || 1) % 7;
        var domVal = Math.max(1, Math.min(28, Number((document.getElementById("evRepSchedDom") || {}).value || 1)));
        var timeVal = String((document.getElementById("evRepSchedTime") || {}).value || "09:00");
        var tp = timeVal.split(":");
        var hh = String(Number(tp[0] || 9)).padStart(2, "0");
        var mm = String(Number(tp[1] || 0)).padStart(2, "0");
        var hasXlsx = Boolean((document.getElementById("evRepSchedAttXlsx") || {}).checked);
        var hasPdf = Boolean((document.getElementById("evRepSchedAttPdf") || {}).checked);
        var isEn = String(langVal).toLowerCase() === "en";
        var titleMapKo = {
          "operations-security-live": "운영·보안 보고서",
          "security-posture-live": "보안 · Entra 로그인·감사 종합 분석 보고서",
          "audit-governance-live": "운영 이력 · 위변조 점검 보고서",
          "retention-policy-live": "운영 데이터 보관 정책 보고서",
          "ontology-scope-inventory-live": "연결 구독 · 리소스 그룹 범위 보고서",
          "executive-brief-live": "FDAI 자율 운영 현황 보고서"
        };
        var titleMapEn = {
          "operations-security-live": "Operations and Security Report",
          "security-posture-live": "Security & Entra Log Forensics Report",
          "audit-governance-live": "Operations History & Integrity Report",
          "retention-policy-live": "Operational Data Retention Policy Report",
          "ontology-scope-inventory-live": "Connected Subscription & Scope Report",
          "executive-brief-live": "FDAI Autonomous Operations Executive Report"
        };
        var title = (isEn ? titleMapEn[repId] : titleMapKo[repId]) || reportLabel(repId);
        var wdKo = ["일", "월", "화", "수", "목", "금", "토"];
        var wdEn = ["Sun", "Mon", "Tue", "Wed", "Thu", "Fri", "Sat"];
        var cadTag = cadVal === "daily"
          ? (isEn ? "Daily " + hh + ":" + mm : "매일 " + hh + ":" + mm)
          : cadVal === "monthly"
            ? (isEn ? "Monthly D" + domVal + " " + hh + ":" + mm : "매월 " + domVal + "일 " + hh + ":" + mm)
            : (isEn ? "Weekly " + wdEn[wdVal] + " " + hh + ":" + mm : "매주 " + wdKo[wdVal] + " " + hh + ":" + mm);
        var winKoMap = { "24h": "24시간", "7d": "7일", "30d": "30일", "90d": "90일" };
        var winLabel = isEn ? winVal : (winKoMap[winVal] || winVal);
        var attLabel = [hasXlsx && "Excel", hasPdf && "PDF", wantsPptx() && "PPT"].filter(Boolean).join("+") || "Report";
        return "[" + cadTag + "] " + title + " (" + winLabel + " · " + attLabel + ")";
      }

      function updateAutoNamePreview() {
        if (!autoNameValEl) return;
        autoNameValEl.textContent = computeAutoScheduleName();
      }

      function syncCadenceFields() {
        var cad = cadenceSel ? cadenceSel.value : "weekly";
        if (weekdayWrap) weekdayWrap.hidden = cad !== "weekly";
        if (domWrap) domWrap.hidden = cad !== "monthly";
        updateAutoNamePreview();
      }

      function reportLabel(id) {
        switch (id) {
          case "operations-security-live":
            return tr("운영·보안 보고서", "Operations and Security Report");
          case "security-posture-live":
            return tr("보안 · Entra 로그인·감사 종합 분석 보고서", "Security & Entra Log Forensics Report");
          case "audit-governance-live":
            return tr("운영 이력 · 위변조 점검 보고서", "Operations History & Integrity Report");
          case "retention-policy-live":
            return tr("운영 데이터 보관 정책 보고서", "Data Retention Policy Report");
          case "ontology-scope-inventory-live":
            return tr("연결 구독 · 리소스 그룹 범위 보고서", "Connected Subscription & Scope Report");
          default:
            return tr("FDAI 자율 운영 현황 보고서", "FDAI Autonomous Operations Report");
        }
      }

      function cadenceLabel(item) {
        var hh = String(item.hour || 0).padStart(2, "0");
        var mm = String(item.minute || 0).padStart(2, "0");
        var tz = item.timezone || "Asia/Seoul";
        var weekdaysKo = ["일", "월", "화", "수", "목", "금", "토"];
        var weekdaysEn = ["Sun", "Mon", "Tue", "Wed", "Thu", "Fri", "Sat"];
        var wdIdx = Number(item.weekday || 0) % 7;
        if (item.cadence === "daily") {
          return tr("매일 " + hh + ":" + mm + " (" + tz + ")", "Daily " + hh + ":" + mm + " (" + tz + ")");
        }
        if (item.cadence === "monthly") {
          return tr(
            "매월 " + (item.day_of_month || 1) + "일 " + hh + ":" + mm + " (" + tz + ")",
            "Monthly day " + (item.day_of_month || 1) + " " + hh + ":" + mm + " (" + tz + ")"
          );
        }
        return tr(
          "매주 " + weekdaysKo[wdIdx] + "요일 " + hh + ":" + mm + " (" + tz + ")",
          "Weekly " + weekdaysEn[wdIdx] + " " + hh + ":" + mm + " (" + tz + ")"
        );
      }

      function statusMeta(st) {
        switch (st) {
          case "sent":
            return { tone: "tone-live", text: tr("발송 완료", "Sent") };
          case "dry_run_unconfigured":
            return { tone: "tone-human", text: tr("첨부만 생성 (메일 설정 안 됨)", "Files only (mail not set up)") };
          case "skipped_unmeasured":
            return { tone: "tone-human", text: tr("보내지 않음 (측정값 없음)", "Not sent (no measured data)") };
          case "failed":
            return { tone: "tone-sec", text: tr("발송 실패", "Failed") };
          default:
            return { tone: "tone-neutral", text: tr("실행 대기", "Scheduled") };
        }
      }

      function mkEl(tag, attrs, children) {
        var node = document.createElement(tag);
        if (attrs) {
          Object.keys(attrs).forEach(function (k) {
            if (k === "className") node.className = attrs[k];
            else if (k === "text") node.textContent = attrs[k];
            else if (attrs[k] != null) node.setAttribute(k, String(attrs[k]));
          });
        }
        if (Array.isArray(children)) {
          children.forEach(function (c) {
            if (c != null) node.appendChild(typeof c === "string" ? document.createTextNode(c) : c);
          });
        }
        return node;
      }

      function renderTransport(t) {
        if (!transportBadge) return;
        var active = (t && t.active_transport) || "unconfigured";
        var configured = Boolean(t && t.configured);
        transportBadge.className = "cs-badge " + (configured ? "tone-live" : "tone-human");
        transportBadge.textContent = "";
        var microsoft365 = active === "graph_mail" || active === "mail_sign_in";
        var broken = microsoft365 && !configured;
        var m365Label = broken ? tr("Microsoft 365 메일 설정 오류", "Microsoft 365 mail settings error") : tr("Microsoft 365 메일로 발송", "Sending through Microsoft 365");
        var labelMap = {
          acs_email: tr("ACS 이메일로 발송 (2028-09-30 종료 예정)", "Sending through ACS Email (retires 2028-09-30)"),
          graph_mail: m365Label,
          mail_sign_in: m365Label,
          smtp: tr("SMTP 메일 서버로 발송", "Sending through an SMTP server"),
          unconfigured: tr("메일 발송 설정 안 됨", "Mail not set up")
        };
        transportBadge.appendChild(document.createTextNode(labelMap[active] || active));
        if (acsBanner) {
          acsBanner.hidden = configured;
        }
        if (acsTitle) {
          acsTitle.textContent = broken
            ? tr("Microsoft 365 메일 설정에 잘못된 값이 있어 발송할 수 없습니다.", "Mail cannot be sent because the Microsoft 365 mail settings are not valid.")
            : tr("보고서 메일 발송이 설정되지 않았습니다.", "Report mail is not set up.");
        }
        if (acsSub) {
          acsSub.textContent = tr(
            "설정에서 Microsoft 365 사서함을 연결하면 예약한 보고서를 메일로 보냅니다.",
            "Connect a Microsoft 365 mailbox in Settings to mail your scheduled reports."
          );
        }
        if (mailSettingsLink) {
          mailSettingsLink.textContent = tr("메일 연결 설정", "Set up mail");
        }
        if (acsActivateBtn && !acsBusy) {
          acsActivateBtn.hidden = broken;
          acsActivateBtn.textContent = tr("기존 ACS 연결", "Connect existing ACS");
        }
        if (transportHint) {
          transportHint.hidden = !configured;
          if (configured) {
            var acsRes = t && t.acs_resource && t.acs_resource.acs_name
              ? " · " + t.acs_resource.acs_name
              : "";
            transportHint.textContent = tr(
              "발신 주소: " + ((t && t.sender_masked) || "-") + acsRes + " · Excel·PDF 첨부 보고서를 자동 발송합니다.",
              "Sender: " + ((t && t.sender_masked) || "-") + acsRes + " · Automatically delivers Excel & PDF report attachments."
            );
          }
        }
      }

      function activateAcsEmail() {
        if (acsBusy) return;
        acsBusy = true;
        if (acsActivateBtn) {
          acsActivateBtn.disabled = true;
          acsActivateBtn.textContent = tr("찾는 중", "Searching");
        }
        setFeedback("busy", tr("구독에서 이미 사용 중인 ACS 이메일을 찾고 있습니다.", "Looking for an ACS Email resource that already exists in the subscription."));
        fetch("/api/v1/evidence/reports/schedules/acs-activate", {
          method: "POST",
          credentials: "same-origin",
          headers: { "Content-Type": "application/json", Accept: "application/json" },
          body: JSON.stringify({ confirmed: true })
        })
          .then(function (resp) {
            return resp.json().then(function (body) {
              return { ok: resp.ok, body: body };
            });
          })
          .then(function (res) {
            if (!res.ok || !res.body || !res.body.ok) {
              var errCode = (res.body && res.body.error) || "acs_activate_failed";
              var detail = (res.body && res.body.detail) || errCode;
              var friendly = errCode === "no_existing_acs"
                ? tr("구독에 사용할 수 있는 ACS 이메일이 없습니다. ACS는 종료 예정이라 새로 만들지 않습니다. 설정에서 Microsoft 365 메일을 연결하세요.", "The subscription has no usable ACS Email. FDAI does not create one because ACS is being retired. Set up Microsoft 365 mail in Settings.")
                : tr("ACS를 연결하지 못했습니다: ", "Could not connect ACS: ") + detail;
              setFeedback("error", friendly);
            } else {
              var acs = res.body.acs || {};
              if (res.body.mail_transport) {
                renderTransport(res.body.mail_transport);
              }
              var msg = tr(
                "기존 ACS 이메일(" + (acs.acs_name || "ACS") + " · " + (acs.sender_masked || "-") + ")을 연결했습니다. ACS 이메일은 2028-09-30에 종료됩니다.",
                "Connected the existing ACS Email (" + (acs.acs_name || "ACS") + " · " + (acs.sender_masked || "-") + "). ACS Email retires on 2028-09-30."
              );
              setFeedback("done", msg);
              loadSchedules();
            }
          })
          .catch(function (err) {
            window.__fdaiReportDiag?.("evidence-schedules-acs", err);
            setFeedback("error", tr("네트워크 오류로 ACS를 연결하지 못했습니다.", "Network error while connecting ACS Email."));
          })
          .finally(function () {
            acsBusy = false;
            if (acsActivateBtn) {
              acsActivateBtn.disabled = false;
              acsActivateBtn.textContent = tr("기존 ACS 연결", "Connect existing ACS");
            }
          });
      }

      /* Creators whose account is certainly gone or off. The mails go on until a person stops them. */
      var closedCreators = {};
      function creatorNote(item) {
        var state = closedCreators[String(item.created_by || "").toLowerCase()];
        if (state === "deleted") return tr("만든 계정이 삭제됨", "Creator's account deleted");
        if (state === "disabled") return tr("만든 계정이 꺼짐", "Creator's account disabled");
        return "";
      }
      function loadCreators() {
        fetch("/api/v1/evidence/reports/schedules/creators", { credentials: "same-origin", headers: { Accept: "application/json" } })
          .then(function (resp) { return resp.ok ? resp.json() : null; })
          .then(function (data) {
            closedCreators = (data && data.closed) || {};
            if (lastItems && Object.keys(closedCreators).length) renderSchedules(lastItems.items || []);
          })
          // Without an answer nothing is claimed about anybody.
          .catch(function () {});
      }

      function renderSchedules(items) {
        if (!listBody) return;
        listBody.textContent = "";
        if (!Array.isArray(items) || items.length === 0) {
          listBody.appendChild(
            mkEl("tr", null, [
              mkEl("td", {
                colspan: "6",
                className: "ops-muted",
                text: tr(
                  "등록된 일정이 없습니다. 아래에서 새 일정을 추가하세요.",
                  "No schedule yet. Add one below."
                )
              })
            ])
          );
          return;
        }

        items.forEach(function (item) {
          var st = statusMeta(item.last_run_status);
          var attWrap = mkEl("div", { style: "display:flex;gap:4px;flex-wrap:wrap" });
          (item.attachments || []).forEach(function (fmt) {
            attWrap.appendChild(
              mkEl("span", {
                className: "cs-badge tone-neutral",
                text: fmt === "xlsx" ? "Excel (.xlsx)" : fmt === "pptx" ? "PowerPoint (.pptx)" : "PDF (" + (item.pdf_variant === "executive" ? tr("요약", "Exec") : tr("상세", "Detail")) + ")"
              })
            );
          });

          var recList = Array.isArray(item.recipients) ? item.recipients : [];
          var recText = recList.length <= 2
            ? recList.join(", ")
            : recList.slice(0, 2).join(", ") + " +" + (recList.length - 2);

          var runBtn = mkEl("button", {
            type: "button",
            className: "cs-btn cs-btn-sm",
            text: tr("지금 발송", "Send Now")
          });
          runBtn.addEventListener("click", function () {
            runScheduleNow(item.id, runBtn);
          });

          var toggleEnBtn = mkEl("button", {
            type: "button",
            className: "cs-btn cs-btn-sm",
            text: item.enabled ? tr("일시정지", "Pause") : tr("재개", "Resume")
          });
          toggleEnBtn.addEventListener("click", function () {
            toggleScheduleEnabled(item.id, !item.enabled);
          });

          var delBtn = mkEl("button", {
            type: "button",
            className: "cs-btn cs-btn-sm",
            text: tr("삭제", "Delete")
          });
          delBtn.addEventListener("click", function () {
            // A deleted schedule cannot be brought back, so the button asks once more.
            if (!delBtn.dataset.sure) {
              delBtn.dataset.sure = "1";
              delBtn.textContent = tr("정말 삭제", "Really delete");
              window.setTimeout(function () { delete delBtn.dataset.sure; delBtn.textContent = tr("삭제", "Delete"); }, 4000);
              return;
            }
            deleteSchedule(item.id);
          });

          var actions = mkEl("div", { style: "display:flex;gap:6px;flex-wrap:wrap" }, [
            runBtn,
            toggleEnBtn,
            delBtn
          ]);

          var stateBadge = mkEl("span", { className: "cs-badge " + st.tone }, [st.text]);
          var pauseNote = item.enabled
            ? null
            : mkEl("div", { className: "ops-muted", style: "font-size:12px;margin-top:2px", text: tr("일시정지됨", "Paused") });

          var creator = creatorNote(item);
          var stateParts = [stateBadge, pauseNote, creator ? mkEl("div", { style: "margin-top:4px" }, [mkEl("span", { className: "cs-badge tone-human", text: creator })]) : null];

          var row = mkEl("tr", null, [
              mkEl("td", null, [
                mkEl("strong", { text: item.name || "-" }),
                mkEl("div", { className: "ops-muted", style: "font-size:12px", text: reportLabel(item.report_id) + " · " + (item.window || "7d") + " · " + String(item.lang || "ko").toUpperCase() })
              ]),
              mkEl("td", null, [attWrap]),
              mkEl("td", null, [
                mkEl("div", { text: cadenceLabel(item) }),
                mkEl("div", { className: "ops-muted", style: "font-size:12px", text: tr("다음: ", "Next: ") + window.fdaiReportUi.when(item.next_run_at_utc) })
              ]),
              mkEl("td", { text: recText || "-" }),
              mkEl("td", null, stateParts),
              mkEl("td", null, [actions])
            ]);
          listBody.appendChild(window.FdaiParts.drawer.bindRow(row, function (node) {
            window.fdaiReportUi.openSchedule(item, { state: statusMeta, report: reportLabel, cadence: cadenceLabel, creator: creatorNote, runs: lastRuns }, node);
          }));
        });
      }

      function renderRuns(runs) {
        if (!runsBody) return;
        runsBody.textContent = "";
        if (!Array.isArray(runs) || runs.length === 0) {
          runsBody.appendChild(
            mkEl("tr", null, [
              mkEl("td", {
                colspan: "5",
                className: "ops-muted",
                text: tr("아직 발송 실행 이력이 없습니다.", "No delivery runs recorded yet.")
              })
            ])
          );
          return;
        }
        runs.slice(0, 10).forEach(function (r) {
          var st = statusMeta(r.status);
          var attSummary = (Array.isArray(r.attachments) ? r.attachments : [])
            .map(function (a) {
              var kb = Math.ceil(Number(a.bytes || 0) / 1024);
              return (a.filename || "file") + " (" + kb + "KB)";
            })
            .join(", ");
          runsBody.appendChild(
            mkEl("tr", null, [
              mkEl("td", { text: window.fdaiReportUi.when(r.executed_at_utc) }),
              mkEl("td", { text: r.schedule_name || "-" }),
              mkEl("td", null, [
                mkEl("span", { className: "cs-badge " + st.tone }, [st.text])
              ]),
              mkEl("td", { text: (r.transport || "-") + " · " + String(r.recipient_count || 0) + tr("명", " recips") }),
              mkEl("td", { style: "font-size:12px", text: attSummary || (r.detail || "-") })
            ])
          );
        });
      }

      function loadSchedules() {
        if (window.fdaiIsPanelDisabled?.("reports")) return;
        fetch("/api/v1/evidence/reports/schedules", {
          method: "GET",
          credentials: "same-origin",
          headers: { Accept: "application/json" }
        })
          .then(function (resp) {
            if (!resp.ok) throw new Error("http_" + resp.status);
            return resp.json();
          })
          .then(function (data) {
            renderTransport(data.mail_transport || {});
            lastRuns = data.recent_runs || [];
            lastItems = data;
            renderSchedules(data.items || []);
            renderRuns(lastRuns);
            loadCreators();
          })
          .catch(function (err) {
            window.__fdaiReportDiag?.("evidence-schedules", err);
            setFeedback("error", tr("발송 일정 목록을 불러오지 못했습니다.", "Failed to load report schedules."));
            if (!lastItems) listBody.replaceChildren(mkEl("tr", null, [mkEl("td", { colspan: "6", className: "ops-muted", text: tr("일정을 불러오지 못했습니다. 일정이 없다는 뜻이 아닙니다.", "The schedules could not be read. This does not mean that there are none.") })]));
          });
      }

      function runScheduleNow(id, btn) {
        if (schedBusy) return;
        schedBusy = true;
        var orig = btn ? btn.textContent : "";
        if (btn) {
          btn.disabled = true;
          btn.textContent = tr("생성·발송 중...", "Sending...");
        }
        setFeedback("busy", tr("실측 Excel/PDF 첨부파일을 생성해 이메일 발송을 진행하고 있습니다...", "Generating real Excel/PDF attachments and dispatching email..."));
        fetch("/api/v1/evidence/reports/schedules/" + encodeURIComponent(id) + "/run-now", {
          method: "POST",
          credentials: "same-origin",
          headers: { Accept: "application/json" }
        })
          .then(asked)
          .then(function (res) {
            if (!res.ok) {
              setFeedback("error", tr("메일을 보내지 못했습니다. ", "The mail was not sent. ") + whyNot(res.status, res.body));
            } else {
              var rec = res.body.receipt || {};
              var msg = rec.status === "sent"
                ? tr("이메일 첨부 발송이 완료되었습니다 (" + (rec.attachments || []).length + "개 파일).", "Email with " + (rec.attachments || []).length + " attachment(s) sent.")
                : rec.status === "dry_run_unconfigured"
                  ? tr(
                      "메일 발송이 설정되지 않아 첨부 파일 " + (rec.attachments || []).length + "개만 만들고 보내지 않았습니다. 위의 '메일 연결 설정'에서 연결하세요.",
                      "Mail is not set up, so " + (rec.attachments || []).length + " attachment(s) were generated but not sent. Use 'Set up mail' above."
                    )
                  : rec.status === "skipped_unmeasured"
                    ? tr("측정값이 없어 메일을 보내지 않았습니다. 데이터베이스 연결을 확인하세요.", "There is no measured data, so no mail was sent. Check the database connection.")
                    : tr("메일을 보내지 못했습니다: ", "The mail was not sent: ") + (rec.detail || rec.status);
              setFeedback(rec.status === "sent" ? "done" : "error", msg);
              loadSchedules();
            }
          })
          .catch(function (err) {
            window.__fdaiReportDiag?.("evidence-schedules", err);
            setFeedback("error", tr("네트워크 오류로 발송 실행에 실패했습니다.", "Network error while sending scheduled report."));
          })
          .finally(function () {
            schedBusy = false;
            if (btn) {
              btn.disabled = false;
              btn.textContent = orig;
            }
          });
      }

      function toggleScheduleEnabled(id, enabled) {
        fetch("/api/v1/evidence/reports/schedules/" + encodeURIComponent(id), {
          method: "PATCH",
          credentials: "same-origin",
          headers: { "Content-Type": "application/json", Accept: "application/json" },
          body: JSON.stringify({ enabled: enabled })
        })
          .then(asked)
          .then(function (res) {
            if (!res.ok) { setFeedback("error", tr("일정 상태를 바꾸지 못했습니다. ", "The schedule was not changed. ") + whyNot(res.status, res.body)); return; }
            setFeedback("done", enabled ? tr("발송 일정을 재개했습니다.", "Schedule resumed.") : tr("발송 일정을 일시정지했습니다.", "Schedule paused."));
            loadSchedules();
          })
          .catch(function () {
            setFeedback("error", tr("일정 상태 변경에 실패했습니다.", "Failed to update schedule state."));
          });
      }

      function deleteSchedule(id) {
        fetch("/api/v1/evidence/reports/schedules/" + encodeURIComponent(id), {
          method: "DELETE",
          credentials: "same-origin",
          headers: { Accept: "application/json" }
        })
          .then(asked)
          .then(function (res) {
            if (!res.ok) { setFeedback("error", tr("일정을 지우지 못했습니다. ", "The schedule was not deleted. ") + whyNot(res.status, res.body)); return; }
            setFeedback("done", tr("정기 발송 일정을 삭제했습니다.", "Schedule deleted."));
            loadSchedules();
          })
          .catch(function () {
            setFeedback("error", tr("일정 삭제에 실패했습니다.", "Failed to delete schedule."));
          });
      }

      if (cadenceSel) {
        cadenceSel.addEventListener("change", syncCadenceFields);
        syncCadenceFields();
      }
      [
        "evRepSchedReportId",
        "evRepSchedWindow",
        "evRepSchedLang",
        "evRepSchedWeekday",
        "evRepSchedDom",
        "evRepSchedTime",
        "evRepSchedAttXlsx",
        "evRepSchedAttPdf",
        "evRepSchedAttPptx"
      ].forEach(function (id) {
        var el = document.getElementById(id);
        if (el) {
          el.addEventListener("change", updateAutoNamePreview);
          el.addEventListener("input", updateAutoNamePreview);
        }
      });
      if (reportSel) reportSel.addEventListener("change", syncReportFields);
      syncReportFields();
      ["evRepSchedRecipients", "evRepSchedHideNames"].forEach(function (id) {
        var el = document.getElementById(id);
        if (!el) return;
        el.addEventListener("input", syncOutsideHint);
        el.addEventListener("change", syncOutsideHint);
      });
      /* The report language starts as the language of the page; the user may still choose the other one. */
      function followPageLanguage() {
        var langSel = document.getElementById("evRepSchedLang");
        if (langSel) langSel.value = document.documentElement.lang === "en" ? "en" : "ko";
        updateAutoNamePreview();
      }
      followPageLanguage();
      window.addEventListener("fdai:locale-change", followPageLanguage);
      window.addEventListener("DOMContentLoaded", followPageLanguage);

      if (acsActivateBtn) {
        acsActivateBtn.addEventListener("click", activateAcsEmail);
      }

      if (toggleBtn) {
        toggleBtn.addEventListener("click", function () {
          window.fdaiReportUi.show("mail", true);
          var repState = window.fdaiReportUi.state();
          if (reportSel && repState.selectedId) {
            var opt = reportSel.querySelector('option[value="' + repState.selectedId + '"]');
            if (opt) reportSel.value = repState.selectedId;
          }
          updateAutoNamePreview();
          loadSchedules();
        });
      }

      if (refreshBtn) {
        refreshBtn.addEventListener("click", function () {
          loadSchedules();
        });
      }

      if (form) {
        form.addEventListener("submit", function (ev) {
          ev.preventDefault();
          if (schedBusy) return;
          var repIdVal = (reportSel && reportSel.value) || "security-posture-live";
          var winVal = (document.getElementById("evRepSchedWindow") || {}).value || "7d";
          var langVal = (document.getElementById("evRepSchedLang") || {}).value || "ko";
          var pdfVarVal = (document.getElementById("evRepSchedPdfVariant") || {}).value || "detailed";
          var cadVal = (cadenceSel && cadenceSel.value) || "weekly";
          var wdVal = Number((document.getElementById("evRepSchedWeekday") || {}).value || 1);
          var domVal = Number((document.getElementById("evRepSchedDom") || {}).value || 1);
          var timeVal = String((document.getElementById("evRepSchedTime") || {}).value || "09:00");
          var timeParts = timeVal.split(":");
          var hourVal = Number(timeParts[0] || 9);
          var minVal = Number(timeParts[1] || 0);
          var tzVal = (document.getElementById("evRepSchedTz") || {}).value || "Asia/Seoul";
          var recRaw = (document.getElementById("evRepSchedRecipients") || {}).value || "";
          var attachXlsx = Boolean((document.getElementById("evRepSchedAttXlsx") || {}).checked);
          var attachPdf = Boolean((document.getElementById("evRepSchedAttPdf") || {}).checked);

          var attachments = [];
          if (attachXlsx) attachments.push("xlsx");
          if (attachPdf) attachments.push("pdf");
          if (wantsPptx()) attachments.push("pptx");

          if (!attachments.length) {
            setFeedback("error", tr("Excel(.xlsx) 또는 PDF(.pdf) 첨부 형식을 1개 이상 선택하세요.", "Select at least one attachment format (Excel or PDF)."));
            return;
          }
          var recipients = recRaw
            .split(/[,;\n]+/)
            .map(function (s) { return s.trim(); })
            .filter(Boolean);
          if (!recipients.length) {
            setFeedback("error", tr("수신자 이메일 주소를 1개 이상 입력하세요.", "Enter at least one recipient email address."));
            return;
          }

          schedBusy = true;
          if (submitBtn) submitBtn.disabled = true;
          setFeedback("busy", tr("정기 이메일 발송 일정을 저장하고 있습니다...", "Saving scheduled email delivery..."));

          fetch("/api/v1/evidence/reports/schedules", {
            method: "POST",
            credentials: "same-origin",
            headers: { "Content-Type": "application/json", Accept: "application/json" },
            body: JSON.stringify({
              enabled: true,
              report_id: repIdVal,
              window: winVal,
              scope: window.fdaiReportUi.state().scope || "all",
              lang: langVal,
              pdf_variant: pdfVarVal,
              hide_names: isOperationsReport() && Boolean((document.getElementById("evRepSchedHideNames") || {}).checked),
              attachments: attachments,
              recipients: recipients,
              cadence: cadVal,
              weekday: wdVal,
              day_of_month: domVal,
              hour: hourVal,
              minute: minVal,
              timezone: tzVal
            })
          })
            .then(asked)
            .then(function (res) {
              if (!res.ok) {
                setFeedback("error", tr("일정을 저장하지 못했습니다. ", "The schedule was not saved. ") + whyNot(res.status, res.body));
              } else {
                var createdName = (res.body.schedule && res.body.schedule.name) || computeAutoScheduleName();
                setFeedback("done", tr("정기 발송 일정이 자동 명명되어 등록되었습니다: ", "Scheduled report registered automatically: ") + createdName);
                loadSchedules();
              }
            })
            .catch(function (err) {
              window.__fdaiReportDiag?.("evidence-schedules", err);
              setFeedback("error", tr("네트워크 오류로 일정 등록에 실패했습니다.", "Network error while saving schedule."));
            })
            .finally(function () {
              schedBusy = false;
              if (submitBtn) submitBtn.disabled = false;
            });
        });
      }

      /* Text made here follows the language of the page. */
      window.addEventListener("fdai:i18n-ready", function () {
        if (!lastItems) return;
        renderTransport(lastItems.mail_transport || {});
        renderSchedules(lastItems.items || []);
        renderRuns(lastRuns);
        syncOutsideHint();
      });
      // The shared parts load after this script, and a fast answer must not come before them.
      if (window.FdaiParts) loadSchedules();
      else document.addEventListener("DOMContentLoaded", loadSchedules, { once: true });
    })();
