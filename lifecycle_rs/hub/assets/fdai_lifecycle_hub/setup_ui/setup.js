// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

"use strict";

(() => {
  // Pure helpers shared by the wizard; exposed on mountSetupWizard.helpers for behavioural tests.
  function wlCsvEscape(v) {
    let s = String(v ?? "");
    // Neutralize spreadsheet formula injection: a leading = + - @ (or tab/CR) is prefixed with '.
    if (/^[=+\-@\t\r]/.test(s)) s = `'${s}`;
    return /[",\r\n]/.test(s) ? `"${s.replace(/"/g, '""')}"` : s;
  }
  function wlTsvEscape(v) {
    const s = String(v ?? "").replace(/[\t\r\n]+/g, " ").trim();
    return /^[=+\-@]/.test(s) ? `'${s}` : s;
  }
  function wlFormatDirection(dir, isKo) {
    if (dir === "inbound") return isKo ? "Inbound" : "Inbound";
    if (dir === "internal") return isKo ? "PE/내부" : "Internal";
    return isKo ? "Outbound" : "Outbound";
  }
  function wlFormatLifecycle(life, isKo) {
    if (life === "deploy-only") return isKo ? "배포 시점만" : "Deploy only";
    if (life === "optional") return isKo ? "선택" : "Optional";
    return isKo ? "상시 필수" : "Always-on";
  }
  function wlFormatResolution(res, isKo) {
    if (res === "observed") return isKo ? "실측 확정" : "Observed";
    if (res === "dynamic-at-deploy") return isKo ? "배포 시 확정" : "At deploy";
    return isKo ? "사전 확정" : "Pre-known";
  }
  // Azure assigns some values during deployment. Exports name them instead of showing <placeholders>.
  function wlPlain(value, isKo) {
    return String(value ?? "")
      .replace(/<VNet[^>]*>\/\d+(?: \(([^)]*)\))?/g, (_, range) => `${isKo ? "배포 시 확정" : "set at deployment"}${range ? ` ${range}` : ""}`)
      .replace(/<[^>]+>/g, isKo ? "배포 시 확정" : "set at deployment")
      .replace("auto /24 (selected at deploy)", isKo ? "/24 자동 선택 (배포 시 확정)" : "/24, selected at deployment")
      .replace("Channels tested before Dry Run", isKo ? "드라이런 전에 테스트하는 주소" : "Channels tested before Dry Run");
  }
  function wlDestinations(rule, isKo) {
    const ip = String(rule.ip_or_cidr || "");
    const addresses = ip.includes("<VNet")
      ? wlPlain(ip, isKo).replace(/ \([^)]*\)$/, "")
      // "0.0.0.0/0 -> next hop (10.0.0.4)" describes the route, not a destination.
      : ip.includes("->") ? "" : (ip.match(/\b\d{1,3}(?:\.\d{1,3}){3}(?:\/\d{1,2})?/g) || []).join(", ");
    const seen = new Set();
    const out = [];
    for (const raw of Array.isArray(rule.fqdns) ? rule.fqdns : []) {
      const [, host, note] = /^(?:https?:\/\/)?(.*?)(?: \((.*)\))?$/.exec(String(raw).trim());
      const isIp = /^\d{1,3}(?:\.\d{1,3}){3}$/.test(host);
      const name = isIp ? (note || host)
        : host.replace(/\.<aca-default-domain>$/, "").replace(/^.*<[^>]+>\./, "*.").replace(/:\d+$/, "");
      if (seen.has(name)) continue;
      seen.add(name);
      out.push([name, isIp ? host : addresses]);
    }
    return out.length ? out : [[wlPlain(rule.target_resource, isKo), addresses]];
  }
  // A firewall needs the outside port only: "TCP 443 -> 5290" becomes "TCP 443".
  function wlPorts(value) {
    const ports = String(value || "").replace(/ *->[^,(]*/g, "").replace(/ *\([^)]*\)/g, "").split(",").map(v => v.trim());
    return [...new Set(ports.filter(Boolean))].join(", ");
  }
  // One row for each destination, so the list can be sorted, filtered and copied into a firewall.
  function whitelistExportSheets(wl, isKo) {
    const list = value => (Array.isArray(value) ? value : []);
    const pick = (row, key) => wlPlain((isKo ? row[`${key}_ko`] : "") || row[key] || "", isKo);
    const order = (values, value) => { const i = values.indexOf(value); return i < 0 ? values.length : i; };
    const rank = r => order(["inbound", "outbound", "internal"], r.direction) * 10 + order(["always-on", "deploy-only", "optional"], r.lifecycle);
    const rules = list(wl?.rules).slice().sort((a, b) => rank(a) - rank(b));
    const rows = [];
    rules.forEach((r, i) => wlDestinations(r, isKo).forEach(([host, address], j) => rows.push([
      String(i + 1), wlFormatDirection(r.direction, isKo), wlFormatLifecycle(r.lifecycle, isKo), pick(r, "source"),
      host, address, wlPorts(r.protocol_ports), r.service_tag || "", pick(r, "purpose"), j === 0 ? pick(r, "notes") : "",
    ])));
    const firewall = {
      name: isKo ? "방화벽 규칙" : "Firewall rules",
      headers: isKo
        ? ["규칙", "방향", "허용 시점", "출발지", "목적지", "목적지 IP", "포트", "Azure 서비스 태그", "용도", "비고"]
        : ["Rule", "Direction", "When", "Source", "Destination", "Destination IP", "Port", "Azure service tag", "Purpose", "Notes"],
      widths: [6, 11, 12, 34, 46, 26, 18, 28, 42, 60],
      rows,
    };
    const endpoints = {
      name: "Private Endpoint",
      headers: isKo
        ? ["이름", "대상 리소스", "유형", "서브넷", "사설 IP", "포트", "Private DNS 영역", "도메인"]
        : ["Name", "Target resource", "Type", "Subnet", "Private IP", "Port", "Private DNS zone", "Domain"],
      widths: [38, 28, 34, 30, 26, 14, 40, 56],
      rows: list(wl?.private_endpoints).map(pe => [
        pe.pe_name || "", pe.target_resource || "", pick(pe, "target_type"),
        [pe.subnet_name, wlPlain(pe.subnet_cidr, isKo)].filter(Boolean).join(" "),
        list(pe.assigned_ips).join(", ") || (isKo ? `배포 시 확정 (${pe.ip_count || 1}개)` : `set at deployment (${pe.ip_count || 1})`),
        wlPorts(pe.ports), wlPlain(pe.dns_zone, isKo), list(pe.fqdns).map(v => wlPlain(v, isKo)).join("\n"),
      ]),
    };
    const plan = wl?.subnet_plan || {};
    const network = {
      name: isKo ? "네트워크" : "Network",
      headers: isKo ? ["항목", "값", "설명"] : ["Item", "Value", "Description"],
      widths: [32, 44, 80],
      rows: [
        [isKo ? "리소스 그룹" : "Resource group", wl?.resource_group || "", wl?.region || ""],
        [isKo ? "네트워크 모드" : "Network mode", wl?.network_access_mode || "public", ""],
        ...(plan.vnet_enabled ? [["VNet", plan.vnet_name || "", wlPlain(plan.vnet_cidr, isKo)]] : []),
        ...list(plan.vnet_enabled ? plan.subnets : []).map(sn => [sn.name || "", wlPlain(sn.cidr, isKo), pick(sn, "purpose")]),
        ...(plan.aks_overlay ? [["AKS Overlay", `Pod ${plan.aks_overlay.pod_cidr}`, `Service ${plan.aks_overlay.service_cidr}, DNS ${plan.aks_overlay.dns_service_ip}`]] : []),
        ...list(wl?.dns_notes).map(n => ["DNS", "", (isKo ? n.ko || n.en : n.en || n.ko) || ""]),
      ],
    };
    return [firewall, endpoints, network].filter(sheet => sheet.rows.length > 0);
  }
  const xmlText = value => String(value ?? "").replace(/[\x00-\x08\x0B\x0C\x0E-\x1F]/g, "")
    .replace(/&/g, "&amp;").replace(/</g, "&lt;").replace(/>/g, "&gt;").replace(/"/g, "&quot;");
  function sheetHtml(sheet) {
    const cell = "border:1px solid #cbd5e1;vertical-align:top;padding:4px 6px;mso-number-format:'\\@'";
    const cols = sheet.widths.map(w => `<col width="${w * 7}">`).join("");
    const head = sheet.headers.map(h => `<th style="${cell};background:#0f766e;color:#ffffff;text-align:left">${xmlText(h)}</th>`).join("");
    const body = sheet.rows.map(row => `<tr>${row.map(v => `<td style="${cell}">${xmlText(wlTsvEscape(v))}</td>`).join("")}</tr>`).join("");
    return `<meta charset="utf-8"><table style="border-collapse:collapse;font-size:10pt"><colgroup>${cols}</colgroup><tr>${head}</tr>${body}</table>`;
  }
  // An .xlsx file is a ZIP of XML parts. The parts are stored without compression.
  function zipStored(files) {
    const table = Array.from({ length: 256 }, (_, n) => {
      let c = n;
      for (let k = 0; k < 8; k += 1) c = c & 1 ? (c >>> 1) ^ 0xedb88320 : c >>> 1;
      return c >>> 0;
    });
    const encoder = new TextEncoder();
    const parts = [];
    const central = [];
    let offset = 0;
    const record = fields => {
      const view = new DataView(new ArrayBuffer(fields.reduce((sum, [size]) => sum + size, 0)));
      let at = 0;
      for (const [size, value] of fields) {
        if (size === 4) view.setUint32(at, value, true); else view.setUint16(at, value, true);
        at += size;
      }
      return new Uint8Array(view.buffer);
    };
    for (const [path, xml] of files) {
      const name = encoder.encode(path);
      const data = encoder.encode(xml);
      let crc = 0xffffffff;
      for (const byte of data) crc = table[(crc ^ byte) & 0xff] ^ (crc >>> 8);
      // Version, UTF-8 names, stored, 00:00 on 1980-01-01, checksum, sizes, name length, no extra field.
      const common = [[2, 20], [2, 0x800], [2, 0], [2, 0], [2, 0x21], [4, (crc ^ 0xffffffff) >>> 0], [4, data.length], [4, data.length], [2, name.length], [2, 0]];
      central.push(record([[4, 0x02014b50], [2, 20], ...common, [2, 0], [2, 0], [2, 0], [4, 0], [4, offset]]), name);
      const header = record([[4, 0x04034b50], ...common]);
      parts.push(header, name, data);
      offset += header.length + name.length + data.length;
    }
    const size = central.reduce((sum, part) => sum + part.length, 0);
    const end = record([[4, 0x06054b50], [2, 0], [2, 0], [2, files.length], [2, files.length], [4, size], [4, offset], [2, 0]]);
    const all = [...parts, ...central, end];
    const out = new Uint8Array(all.reduce((sum, part) => sum + part.length, 0));
    let at = 0;
    for (const part of all) { out.set(part, at); at += part.length; }
    return out;
  }
  function buildXlsx(sheets) {
    const column = i => String.fromCharCode(65 + i);
    const xml = body => `<?xml version="1.0" encoding="UTF-8" standalone="yes"?>${body}`;
    const main = "http://schemas.openxmlformats.org/spreadsheetml/2006/main";
    const rel = "http://schemas.openxmlformats.org/officeDocument/2006/relationships";
    const pkg = "http://schemas.openxmlformats.org/package/2006";
    const type = "application/vnd.openxmlformats-officedocument.spreadsheetml";
    const worksheet = sheet => {
      const last = `${column(sheet.headers.length - 1)}${sheet.rows.length + 1}`;
      const row = (values, r, style) => `<row r="${r}">${values.map((v, i) => `<c r="${column(i)}${r}" s="${style}" t="inlineStr"><is><t xml:space="preserve">${xmlText(v)}</t></is></c>`).join("")}</row>`;
      return xml(`<worksheet xmlns="${main}"><sheetViews><sheetView workbookViewId="0"><pane ySplit="1" topLeftCell="A2" activePane="bottomLeft" state="frozen"/></sheetView></sheetViews>` +
        `<cols>${sheet.widths.map((w, i) => `<col min="${i + 1}" max="${i + 1}" width="${w}" customWidth="1"/>`).join("")}</cols>` +
        `<sheetData>${row(sheet.headers, 1, 1)}${sheet.rows.map((v, i) => row(v, i + 2, 2)).join("")}</sheetData><autoFilter ref="A1:${last}"/>` +
        `<pageSetup orientation="landscape" fitToHeight="0"/></worksheet>`);
    };
    const border = ["left", "right", "top", "bottom"].map(side => `<${side} style="thin"><color rgb="FFCBD5E1"/></${side}>`).join("");
    const styles = xml(`<styleSheet xmlns="${main}"><fonts count="2"><font><sz val="10"/><name val="Malgun Gothic"/></font><font><b/><sz val="10"/><color rgb="FFFFFFFF"/><name val="Malgun Gothic"/></font></fonts>` +
      `<fills count="3"><fill><patternFill patternType="none"/></fill><fill><patternFill patternType="gray125"/></fill><fill><patternFill patternType="solid"><fgColor rgb="FF0F766E"/></patternFill></fill></fills>` +
      `<borders count="2"><border/><border>${border}<diagonal/></border></borders><cellStyleXfs count="1"><xf/></cellStyleXfs><cellXfs count="3"><xf xfId="0"/>` +
      `<xf xfId="0" fontId="1" fillId="2" borderId="1" applyFont="1" applyFill="1" applyBorder="1" applyAlignment="1"><alignment vertical="center" wrapText="1"/></xf>` +
      `<xf xfId="0" fontId="0" fillId="0" borderId="1" applyBorder="1" applyAlignment="1"><alignment vertical="top" wrapText="1"/></xf></cellXfs></styleSheet>`);
    const each = make => sheets.map((sheet, i) => make(i + 1, sheet)).join("");
    return zipStored([
      ["[Content_Types].xml", xml(`<Types xmlns="${pkg}/content-types"><Default Extension="rels" ContentType="application/vnd.openxmlformats-package.relationships+xml"/><Default Extension="xml" ContentType="application/xml"/><Override PartName="/xl/workbook.xml" ContentType="${type}.sheet.main+xml"/><Override PartName="/xl/styles.xml" ContentType="${type}.styles+xml"/>${each(n => `<Override PartName="/xl/worksheets/sheet${n}.xml" ContentType="${type}.worksheet+xml"/>`)}</Types>`)],
      ["_rels/.rels", xml(`<Relationships xmlns="${pkg}/relationships"><Relationship Id="rId1" Type="${rel}/officeDocument" Target="xl/workbook.xml"/></Relationships>`)],
      ["xl/workbook.xml", xml(`<workbook xmlns="${main}" xmlns:r="${rel}"><sheets>${each((n, sheet) => `<sheet name="${xmlText(sheet.name)}" sheetId="${n}" r:id="rId${n}"/>`)}</sheets></workbook>`)],
      ["xl/_rels/workbook.xml.rels", xml(`<Relationships xmlns="${pkg}/relationships">${each(n => `<Relationship Id="rId${n}" Type="${rel}/worksheet" Target="worksheets/sheet${n}.xml"/>`)}<Relationship Id="rId${sheets.length + 1}" Type="${rel}/styles" Target="styles.xml"/></Relationships>`)],
      ["xl/styles.xml", styles],
      ...sheets.map((sheet, i) => [`xl/worksheets/sheet${i + 1}.xml`, worksheet(sheet)]),
    ]);
  }
  // Compares the log rows on screen (their sequence numbers) with the newest entries. Rows are only
  // dropped from the top and added at the end, so a screen reader announces just the new lines.
  function logRowChange(shown, entries) {
    const all = { drop: shown.length, add: entries };
    if (!shown.length || !entries.length) return all;
    const drop = shown.findIndex(seq => seq >= entries[0].seq);
    const last = shown[shown.length - 1];
    if (drop < 0 || shown[drop] !== entries[0].seq || last > entries[entries.length - 1].seq) return all;
    // A Hub line can arrive after a later message of this page. Only a full redraw puts it in its place.
    const kept = shown.length - drop;
    if (entries[kept - 1]?.seq !== last) return all;
    return { drop, add: entries.slice(kept) };
  }
  // Messages of this page have a fraction as their number, so they stay after the Hub line that they followed.
  function withPageLogs(entries, pageLogs, level) {
    return [...entries, ...pageLogs.filter(entry => level === "all" || entry.level === level)].sort((a, b) => a.seq - b.seq);
  }

  function isValidVnetCidr(raw) {
    const trimmed = String(raw || "").trim();
    if (!trimmed) return true;
    const m = trimmed.match(/^(\d{1,3})\.(\d{1,3})\.(\d{1,3})\.(\d{1,3})\/(\d{1,2})$/);
    if (!m) return false;
    if (m.slice(1, 6).some(part => /^0\d/.test(part))) return false;
    const o = m.slice(1, 5).map(Number);
    const len = Number(m[5]);
    const priv = o[0] === 10 || (o[0] === 172 && o[1] >= 16 && o[1] <= 31) || (o[0] === 192 && o[1] === 168);
    const hostMask = len === 0 ? 0xffffffff : (0xffffffff >>> len);
    const ipInt = ((o[0] << 24) | (o[1] << 16) | (o[2] << 8) | o[3]) >>> 0;
    return o.every(n => n <= 255) && len >= 16 && len <= 25 && priv && ((ipInt & hostMask) >>> 0) === 0;
  }
  // Azure Container Apps and AKS refuse subnets in 172.30.0.0/16 and 172.31.0.0/16.
  function vnetCidrErrorKey(raw) {
    if (!isValidVnetCidr(raw)) return "invalidVnetCidr";
    return /^172\.3[01]\./.test(String(raw || "").trim()) ? "reservedVnetCidr" : "";
  }
  function cidrBounds(cidr) {
    const m = String(cidr || "").trim().match(/^(\d{1,3})\.(\d{1,3})\.(\d{1,3})\.(\d{1,3})\/(\d{1,2})$/);
    if (!m || Number(m[5]) > 32 || m.slice(1, 5).some(part => Number(part) > 255)) return null;
    const size = 2 ** (32 - Number(m[5]));
    const address = m.slice(1, 5).reduce((sum, part) => sum * 256 + Number(part), 0);
    const start = Math.floor(address / size) * size;
    return { start, end: start + size, size };
  }
  // The first of `ranges` ({ cidr, vnet }) that shares an address with `cidr`.
  function overlappingRange(cidr, ranges) {
    const own = cidrBounds(cidr);
    return own ? ranges.find(range => {
      const other = cidrBounds(range.cidr);
      return other && own.start < other.end && other.start < own.end;
    }) : undefined;
  }
  // The next range of the same size that is free, so the operator can keep a similar address.
  function freeRangeAfter(cidr, ranges) {
    const own = cidrBounds(cidr);
    if (!own) return "";
    const prefix = String(cidr).trim().split("/")[1];
    for (let i = 1, start = own.start + own.size; i <= 256; i += 1, start += own.size) {
      const next = `${[24, 16, 8, 0].map(shift => Math.floor(start / 2 ** shift) % 256).join(".")}/${prefix}`;
      if (vnetCidrErrorKey(next)) return "";
      if (!overlappingRange(next, ranges)) return next;
    }
    return "";
  }

  // Localized operator messages for Bootstrap error codes returned by /setup/api/* (EN/KO).
  const BOOTSTRAP_ERROR_MESSAGES = Object.freeze({
    reserved_vnet_cidr: {
      en: "Azure reserves 172.30.0.0/16 and 172.31.0.0/16. Enter another VNet range, for example 10.42.0.0/24.",
      ko: "172.30.0.0/16과 172.31.0.0/16은 Azure 예약 대역입니다. 다른 VNet 대역을 입력하세요. 예: 10.42.0.0/24",
    },
    deploy_assets_missing: {
      en: "Required deployment assets (AKS manifests or DB migrations) are missing from the deploy script tree. Unset FDAI_BOOTSTRAP_DEPLOY_SCRIPT to use the embedded tree, or point it at a full checkout, then retry.",
      ko: "배포 스크립트 트리에 필요한 배포 자산(AKS 매니페스트 또는 DB 마이그레이션)이 없습니다. FDAI_BOOTSTRAP_DEPLOY_SCRIPT를 해제해 내장 트리를 사용하거나 전체 체크아웃 경로를 지정한 뒤 다시 시도하세요.",
    },
    bootstrap_checkpoint_locked: {
      en: "Another Lifecycle Hub process still owns this deployment checkpoint. Use that Hub, or stop it before starting or resuming here.",
      ko: "다른 Lifecycle Hub 프로세스가 이 배포 체크포인트를 아직 보유하고 있습니다. 해당 Hub를 사용하거나 종료한 뒤 여기서 시작/재개하세요.",
    },
    deployment_process_still_running: {
      en: "A deploy script started before the Lifecycle Hub restarted is still running. Wait for it to finish, or stop the orphaned deployment before resuming.",
      ko: "Lifecycle Hub 재시작 전에 시작된 배포 스크립트가 아직 실행 중입니다. 완료될 때까지 기다리거나 남은 배포를 중지한 뒤 재개하세요.",
    },
    bind_failure_not_resumable: {
      en: "The Phase-2 Entra bind failed on its own job; the deployed Hub is unchanged. Fix the bind cause and run Bind Entra again instead of resuming the deploy plan.",
      ko: "Phase-2 Entra 연결이 별도 작업에서 실패했으며 배포된 Hub는 변경되지 않았습니다. 배포 계획을 재개하지 말고 원인을 해결한 뒤 'Entra 연결'을 다시 실행하세요.",
    },
    hub_entra_bind_failed: {
      en: "Phase-2 Entra bind failed. The deployed Hub is unchanged; fix the cause shown below and run Bind Entra again.",
      ko: "Phase-2 Entra 연결에 실패했습니다. 배포된 Hub는 변경되지 않았으니 아래 원인을 해결한 뒤 'Entra 연결'을 다시 실행하세요.",
    },
    no_orphan_process_running: {
      en: "No orphaned deploy process is running anymore. Refresh status, then Resume from the retained checkpoint.",
      ko: "실행 중인 남은 배포 프로세스가 더 이상 없습니다. 상태를 새로 고친 뒤 저장된 체크포인트에서 재개하세요.",
    },
    orphan_process_terminated: {
      en: "The orphaned deploy script was stopped. Wait about a minute for Azure operations to settle, then Resume.",
      ko: "남은 배포 스크립트를 중지했습니다. Azure 작업이 정리되도록 약 1분 기다린 뒤 재개하세요.",
    },
    hub_restarted_during_execution: {
      en: "The Lifecycle Hub restarted during execution. Inspect the retained checkpoint, then Resume.",
      ko: "실행 중 Lifecycle Hub가 재시작되었습니다. 저장된 체크포인트를 점검한 뒤 재개하세요.",
    },
    workstation_account_not_found: {
      en: "This account is no longer signed in with Azure CLI on this workstation. Use the Azure sign-in button.",
      ko: "이 계정은 더 이상 이 컴퓨터의 Azure CLI에 로그인되어 있지 않습니다. Azure 로그인 버튼을 사용하세요.",
    },
    workstation_sign_in_expired: {
      en: "The Azure CLI sign-in on this computer has expired or cannot reach Azure. Sign in to Azure again.",
      ko: "이 컴퓨터의 Azure 로그인이 만료되었거나 Azure에 연결할 수 없습니다. Azure에 다시 로그인하세요.",
    },
    invalid_workstation_account: {
      en: "The selected account is not valid. Refresh the page and select it again.",
      ko: "선택한 계정이 유효하지 않습니다. 화면을 새로 고친 뒤 다시 선택하세요.",
    },
    execution_already_running: {
      en: "A deployment is already running. Wait for it to finish.",
      ko: "배포가 이미 실행 중입니다. 완료될 때까지 기다리세요.",
    },
    no_active_execution: {
      en: "There is no running deployment to stop.",
      ko: "중지할 실행 중인 배포가 없습니다.",
    },
    insufficient_operator_role: {
      en: "This action requires the Approver role.",
      ko: "이 작업에는 Approver 역할이 필요합니다.",
    },
    invalid_ai_model: {
      en: "Choose whether the installation may create an AI model.",
      ko: "설치할 때 AI 모델을 만들지 여부를 선택하세요.",
    },
    invalid_observe_scope: {
      en: "Choose a management group, the installation subscription, or resource groups for read access.",
      ko: "읽기 권한 범위는 관리 그룹, 설치 구독, 리소스 그룹 중에서 선택하세요.",
    },
    invalid_observe_management_group: {
      en: "Enter the management group ID, not its display name or resource path.",
      ko: "표시 이름이나 리소스 경로가 아닌 관리 그룹 ID를 입력하세요.",
    },
    invalid_observe_reader_group: {
      en: "Enter the object ID of the Entra security group.",
      ko: "Entra 보안 그룹의 개체 ID를 입력하세요.",
    },
    observe_reader_group_requires_scope: {
      en: "A group for the reader identities applies only when read access is granted at a management group.",
      ko: "읽기 전용 관리 ID의 그룹은 읽기 권한 범위가 관리 그룹일 때만 사용합니다.",
    },
    observe_management_group_requires_scope: {
      en: "A management group ID applies only when read access is granted at a management group.",
      ko: "관리 그룹 ID는 읽기 권한 범위가 관리 그룹일 때만 사용합니다.",
    },
    invalid_observe_resource_groups: {
      en: "Enter valid resource group names, separated by commas.",
      ko: "올바른 리소스 그룹 이름을 쉼표로 구분해 입력하세요.",
    },
    observe_resource_groups_require_scope: {
      en: "Resource group names apply only when read access is granted at resource groups.",
      ko: "리소스 그룹 이름은 읽기 권한 범위가 리소스 그룹일 때만 사용합니다.",
    },
    too_many_observe_resource_groups: {
      en: "Enter at most 50 resource groups, or choose the installation subscription.",
      ko: "리소스 그룹은 최대 50개까지 입력할 수 있습니다. 더 많으면 설치 구독을 선택하세요.",
    },
    observe_targets_required: {
      en: "Select at least one subscription or resource group.",
      ko: "구독이나 리소스 그룹을 하나 이상 선택하세요.",
    },
    invalid_observe_targets: {
      en: "A selected subscription or resource group is not valid. Select it again from the list.",
      ko: "선택한 구독이나 리소스 그룹이 올바르지 않습니다. 목록에서 다시 선택하세요.",
    },
    observe_targets_require_scope: {
      en: "Selected subscriptions and resource groups apply only when you select the scope from the list.",
      ko: "선택한 구독과 리소스 그룹은 범위를 목록에서 선택할 때만 사용합니다.",
    },
    too_many_observe_targets: {
      en: "Select at most 100 subscriptions and resource groups. For more, use whole subscriptions or a management group.",
      ko: "구독과 리소스 그룹은 모두 합해 100개까지 선택할 수 있습니다. 더 많으면 구독 전체나 관리 그룹을 사용하세요.",
    },
    observe_scope_immutable_on_resume: {
      en: "Resume cannot change the read access scope. Edit the setup and create a new plan.",
      ko: "재개할 때는 읽기 권한 범위를 바꿀 수 없습니다. 설정을 수정해 새 계획을 만드세요.",
    },
    egress_mode_required: {
      en: "Choose an outbound path for the private network: hub route (UDR) or NAT gateway.",
      ko: "사설 네트워크의 아웃바운드 경로를 선택하세요: 허브 경유(UDR) 또는 NAT 게이트웨이.",
    },
    invalid_egress_mode: {
      en: "The outbound path must be a hub route (UDR) or a NAT gateway.",
      ko: "아웃바운드 경로는 허브 경유(UDR) 또는 NAT 게이트웨이여야 합니다.",
    },
    hub_vnet_id_required: {
      en: "Select the hub VNet, or enter its resource ID.",
      ko: "허브 VNet을 선택하거나 리소스 ID를 입력하세요.",
    },
    invalid_hub_vnet_id: {
      en: "The hub VNet resource ID is not valid.",
      ko: "허브 VNet 리소스 ID가 올바르지 않습니다.",
    },
    egress_next_hop_ip_required: {
      en: "Select the next hop, or enter the private IP address of the hub load balancer or firewall.",
      ko: "다음 홉을 선택하거나 허브 로드 밸런서 또는 방화벽의 사설 IP 주소를 입력하세요.",
    },
    invalid_egress_next_hop_ip: {
      en: "The next hop must be one private IPv4 address.",
      ko: "다음 홉은 사설 IPv4 주소 하나여야 합니다.",
    },
    invalid_hub_peering_name: {
      en: "The peering name on the hub VNet is not valid.",
      ko: "허브 쪽 피어링 이름이 올바르지 않습니다.",
    },
    invalid_fdai_peering_name: {
      en: "The peering name on the FDAI VNet is not valid.",
      ko: "FDAI 쪽 피어링 이름이 올바르지 않습니다.",
    },
    egress_next_hop_requires_udr: {
      en: "A next hop IP applies only to the hub route (UDR).",
      ko: "다음 홉 IP는 허브 경유(UDR)에서만 사용합니다.",
    },
    egress_immutable_on_resume: {
      en: "Resume cannot change the outbound path. Edit the setup and create a new plan.",
      ko: "재개할 때는 아웃바운드 경로를 바꿀 수 없습니다. 설정을 수정해 새 계획을 만드세요.",
    },
    subscription_not_available: {
      en: "The signed-in account cannot use this subscription. Refresh the list or sign in with another account.",
      ko: "로그인한 계정으로 이 구독을 사용할 수 없습니다. 목록을 새로 고치거나 다른 계정으로 로그인하세요.",
    },
    subscription_locked_by_plan: {
      en: "The retained plan keeps its subscription. Reset setup to choose another one.",
      ko: "저장된 계획은 기존 구독을 유지합니다. 다른 구독을 선택하려면 설정을 초기화하세요.",
    },
    dev_channel_not_enabled: {
      en: "This Hub does not install DEV versions. Choose a RELEASE version in the version list.",
      ko: "이 Hub에서는 DEV 버전을 설치할 수 없습니다. 버전 목록에서 RELEASE 버전을 선택하세요.",
    },
    invalid_release_version: {
      en: "The FDAI version is not valid. Choose a version from the list.",
      ko: "FDAI 버전이 올바르지 않습니다. 목록에서 버전을 선택하세요.",
    },
    invalid_release_channel: {
      en: "The release channel is not valid. Use RELEASE, RELEASE_CANDIDATE or DEV.",
      ko: "배포 채널이 올바르지 않습니다. RELEASE, RELEASE_CANDIDATE, DEV 중 하나를 사용하세요.",
    },
    invalid_subscription_id: {
      en: "The subscription ID is not valid.",
      ko: "구독 ID가 올바르지 않습니다.",
    },
    network_change_needs_new_plan: {
      en: "A switch to a private network needs a new plan. Edit the setup, choose an outbound path and create the plan again.",
      ko: "사설 네트워크로 바꾸려면 새 계획이 필요합니다. 설정에서 아웃바운드 경로를 선택하고 계획을 다시 만드세요.",
    },
    network_test_failed: {
      en: "The network test failed. Fix the failed checks and test again, or confirm that you want to deploy anyway.",
      ko: "네트워크 테스트에 실패했습니다. 실패한 항목을 해결한 뒤 다시 테스트하거나, 그대로 배포할지 확인하세요.",
    },
    network_unverified_ack_required: {
      en: "The outbound network is not proven. Test it first, or confirm that you want to deploy without the test.",
      ko: "아웃바운드 네트워크가 검증되지 않았습니다. 먼저 테스트하거나, 테스트 없이 배포할지 확인하세요.",
    },
    network_confirmation_required: {
      en: "Confirm that the network test creates Azure resources.",
      ko: "네트워크 테스트가 Azure 리소스를 만든다는 점을 확인하세요.",
    },
    network_test_not_applicable: {
      en: "This plan has no outbound path to test.",
      ko: "이 계획에는 테스트할 아웃바운드 경로가 없습니다.",
    },
    network_test_needs_live_execution: {
      en: "This server cannot create resources. Restart it with FDAI_BOOTSTRAP_EXECUTE=1 to test the network.",
      ko: "이 서버는 리소스를 만들 수 없습니다. 네트워크를 테스트하려면 FDAI_BOOTSTRAP_EXECUTE=1로 다시 시작하세요.",
    },
  });
  // The candidate to preselect: the only hub VNet that fits, or null. It never guesses.
  function onlyHubCandidate(vnets, nextHopIp, truncated) {
    if (truncated) return null;
    const fits = vnets.filter(v => nextHopIp ? v.next_hops.some(h => h.ip === nextHopIp) : v.next_hops.length > 0);
    return fits.length === 1 ? fits[0] : null;
  }
  // An empty name is valid: the deployment then builds one.
  function isPeeringName(name) {
    return !name || /^[A-Za-z0-9](?:[\w.-]{0,78}\w)?$/.test(name);
  }
  // "<VNet>_to_<connected VNet>". Azure allows 80 characters and two VNet names can be longer, so the
  // longer one is cut.
  function peeringNameFor(from, to) {
    if (!from || !to) return "";
    const room = 80 - "_to_".length;
    const cut = (name, other) => name.slice(0, Math.max(room / 2, room - other.length)).replace(/[.-]+$/, "");
    return `${cut(from, to)}_to_${cut(to, from)}`;
  }
  // Mirrors the deploy script rules. Returns the message key of the first problem, or "".
  function egressInputError(networkMode, egress) {
    if (networkMode === "public") return "";
    const { egress_mode: mode = "", hub_vnet_id: hub = "", egress_next_hop_ip: hop = "" } = egress || {};
    if (!["udr", "nat", "existing"].includes(mode)) return "egressRequired";
    if (mode === "existing") return "";
    if (mode === "udr" && !hub) return "egressHubVnetRequired";
    if (hub && !/^\/subscriptions\/[0-9a-f-]{36}\/resourceGroups\/[\w.()-]{1,90}\/providers\/Microsoft\.Network\/virtualNetworks\/[\w.-]{2,64}$/i.test(hub)) return "invalidHubVnetId";
    if (!isPeeringName(egress.hub_peering_name) || !isPeeringName(egress.fdai_peering_name)) return "invalidPeeringName";
    if (mode === "nat") return "";
    if (!hop) return "egressNextHopRequired";
    const octets = /^(0|[1-9]\d{0,2})\.(0|[1-9]\d{0,2})\.(0|[1-9]\d{0,2})\.(0|[1-9]\d{0,2})$/.exec(hop)?.slice(1).map(Number);
    const [a, b] = octets || [];
    const isPrivate = Boolean(octets) && octets.every(o => o < 256) &&
      (a === 10 || (a === 172 && b >= 16 && b <= 31) || (a === 192 && b === 168));
    return isPrivate ? "" : "invalidEgressNextHop";
  }
  // Mirrors the server rules for the read-access scope. Returns an error code, or "".
  function observeInputError(observe) {
    const { observe_scope: scope, observe_management_group: group = "", observe_resource_groups: names = "" } = observe || {};
    if (scope === "management-group" && group && !(/^[A-Za-z0-9][A-Za-z0-9_.()-]{0,89}$/.test(group) && !group.endsWith("."))) return "invalid_observe_management_group";
    if (scope === "management-group" && !/^(|individual|create|[0-9a-f]{8}(-[0-9a-f]{4}){3}-[0-9a-f]{12})$/i.test(observe.observe_reader_group || "")) return "invalid_observe_reader_group";
    if (scope === "selected") {
      const count = String(observe.observe_targets || "").split(",").filter(Boolean).length;
      return count === 0 ? "observe_targets_required" : count > 100 ? "too_many_observe_targets" : "";
    }
    if (scope !== "rg") return "";
    const list = String(names).split(",").map(v => v.trim()).filter(Boolean);
    if (new Set(list.map(v => v.toLowerCase())).size > 50) return "too_many_observe_resource_groups";
    return list.every(v => /^[\w.()-]{1,90}$/.test(v) && !v.endsWith(".")) ? "" : "invalid_observe_resource_groups";
  }
  function sha256Hex(value) {
    const rotr = (x, n) => (x >>> n) | (x << (32 - n));
    const k = [], h = [];
    for (let n = 2; k.length < 64; n++) {
      let prime = true;
      for (let d = 2; d * d <= n; d++) if (n % d === 0) { prime = false; break; }
      if (!prime) continue;
      const frac = x => ((x - Math.floor(x)) * 0x100000000) | 0;
      if (h.length < 8) h.push(frac(Math.sqrt(n)));
      k.push(frac(Math.cbrt(n)));
    }
    const bytes = [...new TextEncoder().encode(value)];
    const bits = bytes.length * 8;
    bytes.push(0x80);
    while (bytes.length % 64 !== 56) bytes.push(0);
    for (let i = 7; i >= 0; i--) bytes.push(Math.floor(bits / 2 ** (8 * i)) & 0xff);
    for (let at = 0; at < bytes.length; at += 64) {
      const w = [];
      for (let i = 0; i < 16; i++) w[i] = (bytes[at + 4 * i] << 24) | (bytes[at + 4 * i + 1] << 16) | (bytes[at + 4 * i + 2] << 8) | bytes[at + 4 * i + 3];
      for (let i = 16; i < 64; i++) {
        const a = w[i - 15], b = w[i - 2];
        w[i] = (w[i - 16] + (rotr(a, 7) ^ rotr(a, 18) ^ (a >>> 3)) + w[i - 7] + (rotr(b, 17) ^ rotr(b, 19) ^ (b >>> 10))) | 0;
      }
      const v = [...h];
      for (let i = 0; i < 64; i++) {
        const t1 = (v[7] + (rotr(v[4], 6) ^ rotr(v[4], 11) ^ rotr(v[4], 25)) + ((v[4] & v[5]) ^ (~v[4] & v[6])) + k[i] + w[i]) | 0;
        const t2 = ((rotr(v[0], 2) ^ rotr(v[0], 13) ^ rotr(v[0], 22)) + ((v[0] & v[1]) ^ (v[0] & v[2]) ^ (v[1] & v[2]))) | 0;
        v.unshift((t1 + t2) | 0);
        v[4] = (v[4] + t1) | 0;
        v.pop();
      }
      v.forEach((x, i) => { h[i] = (h[i] + x) | 0; });
    }
    return h.map(x => (x >>> 0).toString(16).padStart(8, "0")).join("");
  }
  // Mirrors `enforce_length_safety` of the server. The browser hash API is asynchronous and needs
  // HTTPS, so the short suffix uses the function above.
  function shortenResourceName(name, maxLen, hyphens) {
    if (name.length <= maxLen) return name;
    const short = name.replaceAll("fdai", "aip");
    if (short.length <= maxLen) return short;
    const tail = `${hyphens ? "-" : ""}${sha256Hex(name).slice(0, 6)}`;
    return short.slice(0, maxLen - tail.length).replace(/[-_.]+$/, "") + tail;
  }
  // Accounts that Azure CLI already holds, without the one that is connected now.
  // The server adds this sentence to the completion message only when the installation has no public
  // ingress, so it also covers an existing installation that kept its public address.
  const PRIVATE_ACCESS_MARK = "It has no public address: ";
  function privateAccess(message) {
    return String(message || "").includes(PRIVATE_ACCESS_MARK);
  }
  // Which problems keep this computer from opening the new installation. `check` comes from the Hub
  // (console-access) and `browser` from the hidden frame: "ok", "fail" or "" when it gave no answer.
  // The browser decides whether it opens, and the Hub finds the step that stops it.
  function consoleAccessView(check, browser) {
    const checked = check?.state === "checked", found = checked && Array.isArray(check.problems) ? check.problems : [];
    const answered = found.filter(p => p === "allow" || p === "not_ready");
    let problems = found;
    if (answered.length) problems = answered;
    else if (browser === "ok") problems = [];
    else if (browser === "fail" && checked && check.same_computer === false) problems = check.private ? ["path", "name"] : ["path"];
    else if (browser === "fail" && checked && !found.length) problems = ["browser"];
    // A public address needs no company DNS record, so an unknown name means a blocked way out.
    if (checked && !check.private) problems = [...new Set(problems.map(p => p === "name" ? "path" : p))];
    const state = problems.length ? "fail" : browser === "ok" || (checked && check.https === "ok") ? "ok" : "unknown";
    const all = !checked || check.private ? ["path", "name", "hosts", "tls", "browser"] : ["path", "tls", "browser"];
    // One computer can open the address with a hosts line as soon as the path is open.
    const needed = problems.includes("name") && !problems.includes("path") ? [...problems, "hosts"] : problems;
    return { state, problems, needed, rest: checked ? all.filter(id => !needed.includes(id)) : [] };
  }
  function consoleAccessSteps(check, browser, lang) {
    const t = (ko, en) => lang === "ko" ? ko : en;
    if (check?.state !== "checked") return [];
    const ips = Array.isArray(check.resolved) ? check.resolved.join(", ") : "", at = `${check.used_ip || check.ip || ""}:${check.port || 443}`;
    const dns = {
      ok: ips, missing: t("DNS가 이 이름을 모릅니다", "DNS does not know this name"), timeout: t("DNS가 응답하지 않습니다", "DNS does not answer"),
      other: t(`다른 주소(${ips})로 연결됩니다. 맞는 주소는 ${check.ip}입니다`, `Points to another address (${ips}). The right one is ${check.ip}`),
    }[check.dns] || "";
    const tcp = {
      ok: at, timeout: t(`${at} 응답 없음. 방화벽이 막거나 경로가 없습니다`, `${at} does not answer. A firewall blocks it or there is no route`),
      refused: t(`${at} 연결이 거부됩니다`, `${at} refuses the connection`),
      unreachable: t(`${at}로 가는 경로가 없습니다. VPN 연결을 확인하세요`, `No route to ${at}. Check the VPN connection`),
      skipped: t("주소를 몰라 확인하지 못했습니다", "Not checked, because the address is unknown"),
    }[check.tcp] || "";
    const https = {
      ok: t("응답했습니다", "Answered"), forbidden: t("이 PC의 주소는 허용되지 않습니다 (403)", "The address of this computer is not allowed (403)"),
      status: t(`아직 준비되지 않았습니다 (HTTP ${check.http_status})`, `Not ready yet (HTTP ${check.http_status})`),
      certificate: t("다른 인증서가 왔습니다. 보안 장비가 연결을 검사하는 것 같습니다", "Another certificate came back. A security device probably inspects the connection"),
      cut: t("보안 연결이 중간에 끊깁니다", "The secure connection is cut"), timeout: t("연결은 되지만 응답이 없습니다", "Connected, but no answer"),
      skipped: t("앞 단계가 막혀 확인하지 못했습니다", "Not checked, because an earlier step is blocked"), unknown: t("확인하지 못했습니다", "Could not be checked"),
    }[check.https] || "";
    // These three rows describe the computer of the Hub, which is not always the one of the browser.
    const where = check.same_computer === false ? t("Hub 컴퓨터: ", "Hub computer: ") : "";
    const state = value => value === "ok" ? "ok" : value === "skipped" || value === "unknown" ? "none" : "fail";
    const rows = [
      { label: where + t("이름 찾기 (DNS)", "Name (DNS)"), state: state(check.dns), text: dns },
      { label: where + t("연결 (TCP 443)", "Connection (TCP 443)"), state: state(check.tcp), text: tcp },
      { label: where + t("응답 (HTTPS)", "Answer (HTTPS)"), state: state(check.https), text: https },
    ];
    if (browser) rows.push({ label: t("이 브라우저", "This browser"), state: browser, text: browser === "ok" ? t("응답을 받았습니다", "Received an answer") : t("열리지 않습니다", "Does not open") });
    return rows;
  }
  const consoleAccessRecord = (check, lang) => check.zone
    ? { zone: check.zone, name: "*", line: `*.${check.zone}  A  ${check.ip || (lang === "ko" ? "<사설 IP>" : "<private IP>")}` }
    : { zone: check.host, name: check.host, line: `${check.host}  A  ${check.ip || (lang === "ko" ? "<사설 IP>" : "<private IP>")}` };
  function consoleAccessGuide(id, check, profile, lang) {
    const t = (ko, en) => lang === "ko" ? ko : en, record = consoleAccessRecord(check, lang), dest = check.ip || check.host;
    const range = check.vnet_cidr ? ` (${check.vnet_cidr})` : "", udr = profile?.egress_mode === "udr";
    if (id === "path" && !check.private) return {
      title: t("회사 방화벽에서 나가는 연결 열기", "Open the outbound connection in the company firewall"),
      paragraphs: [t("공개 주소이지만 이 PC의 네트워크에서 막혀 있습니다. 아래 연결을 허용해 달라고 요청하세요.", "The address is public, but the network of this computer blocks it. Ask for this connection to be allowed.")],
      code: `${t("사용자 PC", "User computers")} → ${check.host}  TCP ${check.port || 443}`, points: [],
    };
    if (id === "path") return {
      title: t("방화벽과 경로 열기", "Open the firewall and the route"),
      paragraphs: [t("먼저 이 PC가 사내망이나 VPN에 연결되어 있는지 확인하세요. 연결되어 있다면 아래 연결을 허용해야 합니다.", "First check that this computer is on the company network or VPN. If it is, this connection must be allowed.")],
      code: `${t("사용자 PC와 VPN 대역", "User computers and the VPN range")} → ${dest}  TCP ${check.port || 443}`,
      points: [
        t(`사내망에서 FDAI VNet${range}으로 가는 경로와 돌아오는 경로가 모두 있어야 합니다. 허브 게이트웨이를 거치면 피어링의 게이트웨이 전송이 켜져 있어야 합니다.`, `The company network needs a route to the FDAI VNet${range} and a route back. Through a hub gateway, the peering needs gateway transit.`),
        ...(udr ? [t("이 설치는 나가는 트래픽을 허브 방화벽으로 보냅니다. 들어오는 연결도 같은 방화벽을 거쳐야 응답이 끊기지 않습니다.", "This installation sends its traffic to the hub firewall. Incoming connections must pass the same firewall, or the answers are dropped.")] : []),
        t("앱 서브넷에 NSG를 붙였다면 인바운드 TCP 443도 허용하세요.", "If the app subnet has an NSG, allow inbound TCP 443 there too."),
      ],
    };
    if (id === "name") return {
      title: t("회사 DNS에 이 주소 등록하기", "Make the company DNS know this address"),
      paragraphs: check.zone ? [t("회사 DNS 서버에서 아래 둘 중 하나를 설정합니다.", "Set up one of these two on the company DNS server.")] : [],
      code: record.line,
      points: [
        ...(check.zone ? [t(`조건부 전달자: ${check.zone} 조회를 허브 VNet의 DNS(Azure DNS Private Resolver의 인바운드 주소 또는 DNS 서버)로 넘깁니다. 이 영역이 그 허브 VNet에 연결되어 있어야 합니다. 168.63.129.16은 Azure 밖에서 쓸 수 없습니다.`, `Conditional forwarder: send queries for ${check.zone} to the DNS in the hub VNet (inbound address of Azure DNS Private Resolver, or a DNS server). The zone must be linked to that hub VNet. 168.63.129.16 does not work from outside Azure.`)] : []),
        check.zone
          ? t("직접 등록: 허브에 DNS가 없으면 회사 DNS에 이 영역을 만들고 위 A 레코드를 넣습니다.", "Direct record: without a DNS in the hub, create this zone in the company DNS and add the A record above.")
          : t("직접 등록: 회사 DNS에 위 A 레코드를 넣습니다.", "Direct record: add the A record above to the company DNS."),
      ],
      command: check.dns_link_cli || "",
      commandTitle: t("중앙 DNS 영역을 쓰는 설치라서 허브 연결은 자동으로 만들지 않았습니다. 연결이 없다면 허브 관리자가 실행합니다.", "This installation uses the central DNS zones, so it did not link them to the hub. If the link is missing, a hub administrator runs this."),
    };
    if (id === "hosts") return {
      title: t("DNS 설정 전까지 이 PC에서만 열기 (임시)", "Open it on this computer until DNS is ready (temporary)"),
      paragraphs: [t("관리자 권한으로 연 메모장에서 C:\\Windows\\System32\\drivers\\etc\\hosts 끝에 아래 줄을 추가합니다. macOS와 Linux는 /etc/hosts입니다. 방화벽이 열려 있어야 하고, DNS를 설정한 뒤에는 이 줄을 지우세요.", "Open C:\\Windows\\System32\\drivers\\etc\\hosts in Notepad as administrator and add this line at the end. On macOS and Linux it is /etc/hosts. The firewall must be open, and the line must be removed when DNS is ready.")],
      code: `${check.ip || t("<사설 IP>", "<private IP>")}  ${check.host}`, points: [],
    };
    if (id === "tls") return {
      title: t("보안 장비의 HTTPS 검사에서 제외하기", "Exclude the address from HTTPS inspection"),
      paragraphs: [t("방화벽이나 프록시가 HTTPS를 검사하면 연결이 끊기거나 인증서 경고가 나옵니다. 아래 주소를 검사 예외로 등록해 달라고 요청하세요.", "When a firewall or proxy inspects HTTPS, the connection is cut or the browser shows a certificate warning. Ask for this address to be excluded.")],
      code: check.host, points: [],
    };
    if (id === "allow") return {
      title: t("허용 주소에 이 PC 추가하기", "Add this computer to the allowed addresses"),
      paragraphs: [t(`Console이 정해진 주소에서만 열리도록 설치되었습니다${profile?.console_allowed_cidrs ? ` (현재 ${profile.console_allowed_cidrs})` : ""}. 회사에서 인터넷으로 나가는 공인 IP를 허용 주소에 추가하세요.`, `Console opens only from the allowed addresses${profile?.console_allowed_cidrs ? ` (now ${profile.console_allowed_cidrs})` : ""}. Add the public IP that your company uses for the internet.`)],
      code: "", points: [],
    };
    if (id === "not_ready") return {
      title: t("Console이 시작될 때까지 기다리기", "Wait until Console has started"),
      paragraphs: [t(`네트워크는 열려 있고 Console이 HTTP ${check.http_status}로 응답했습니다. 1~2분 뒤 다시 확인하세요. 계속되면 설치 기록의 로그를 확인하세요.`, `The network is open and Console answered with HTTP ${check.http_status}. Check again in one or two minutes. If it stays, look at the log in the installation record.`)],
      code: "", points: [],
    };
    return {
      title: t("브라우저 설정 확인하기", "Check the browser settings"),
      paragraphs: [t("PC의 네트워크와 브라우저가 서로 다른 경로를 쓸 때 확인합니다.", "Check these when the browser takes another path than the computer.")],
      code: "",
      points: [
        t("Hub를 다른 컴퓨터에서 실행하고 있다면(SSH 터널 등) 이 PC에도 방화벽과 DNS 설정이 필요합니다. 아래 다른 안내를 확인하세요.", "If the Hub runs on another computer (for example through an SSH tunnel), this computer needs the firewall and DNS settings too. See the other guidance below."),
        t(`프록시를 쓴다면 ${check.host}를 프록시 예외에 추가합니다.`, `With a proxy, add ${check.host} to the proxy exceptions.`),
        t("브라우저의 보안 DNS(DNS over HTTPS)를 끕니다. 켜져 있으면 회사 DNS를 거치지 않습니다.", "Turn off secure DNS (DNS over HTTPS) in the browser. It bypasses the company DNS."),
        ...(check.wsl ? [t("Hub가 WSL에서 실행 중입니다. hosts 파일, DNS, VPN은 Windows 쪽 설정이 적용되어야 합니다.", "The Hub runs in WSL. The hosts file, DNS and VPN must be set on the Windows side.")] : []),
      ],
    };
  }
  /** Plain text that the operator sends to the network team as it is. */
  function consoleAccessRequest(check, browser, lang, name = "FDAI Console") {
    const t = (ko, en) => lang === "ko" ? ko : en, record = consoleAccessRecord(check, lang), port = check.port || 443;
    const lines = [
      t(`[${name} 접속 허용 요청]`, `[Request: open access to ${name}]`),
      t("사용자 PC에서 열 수 있도록 아래 설정을 부탁드립니다.", `Please set up the following so that users can open ${name}.`), "",
      `${t("주소", "Address")}: https://${check.host}`, "",
      t("1. 방화벽", "1. Firewall"),
      `- ${t("출발지: 사용자 PC 대역, VPN 대역 (대역을 적어 주세요)", "Source: user computers and the VPN range (fill in the ranges)")}`,
      `- ${t("목적지", "Destination")}: ${check.private ? check.ip || check.host : check.host}`,
      `- ${t("포트", "Port")}: TCP ${port}`,
    ];
    if (check.private) {
      lines.push(
        `- ${t("경로: 사내망과 FDAI VNet 사이 양방향", "Route: both ways between the company network and the FDAI VNet")}${check.vnet_cidr ? ` (${check.vnet_cidr})` : ""}`, "",
        check.zone ? t("2. DNS (둘 중 하나)", "2. DNS (one of the two)") : "2. DNS",
        ...(check.zone ? [`- ${t("조건부 전달자", "Conditional forwarder")}: ${check.zone} → ${t("허브 VNet의 DNS 주소", "address of the DNS in the hub VNet")}`] : []),
        `- ${t("A 레코드", "A record")}: ${record.line}`,
      );
    }
    lines.push("",
      t(`${check.private ? 3 : 2}. 로그인 (이미 Microsoft 365를 쓰면 대부분 열려 있음)`, `${check.private ? 3 : 2}. Sign-in (usually open already where Microsoft 365 is used)`),
      `- ${t("목적지", "Destination")}: login.microsoftonline.com, aadcdn.msauth.net, aadcdn.msftauth.net`, `- ${t("포트", "Port")}: TCP 443`);
    const steps = consoleAccessSteps(check, browser, lang).filter(step => step.text);
    if (steps.length) lines.push("", t("현재 확인 결과", "Current result"), ...steps.map(step => `- ${step.label}: ${step.text}`));
    return lines.join("\n");
  }
  // The account to connect without asking. With several accounts, or when Azure CLI itself uses another
  // identity, the operator chooses: the wrong tenant would be an expensive guess.
  function onlySignedInAccount(detected) {
    const rows = Array.isArray(detected) ? detected : [];
    return rows.length === 1 && rows[0]?.is_default === true ? oneClickAccounts(rows, null)[0] || null : null;
  }
  function oneClickAccounts(detected, active) {
    const same = (a, b) => String(a || "").toLowerCase() === String(b || "").toLowerCase();
    return (Array.isArray(detected) ? detected : []).filter(row =>
      row && typeof row.principal === "string" && row.principal && typeof row.tenant_id === "string" && row.tenant_id &&
      !(active && same(active.user, row.principal) && same(active.tenant_id, row.tenant_id)));
  }
  // View of the `network_test` status object. The test is recommended, never mandatory: `needsAck` tells
  // that a deployment without its proof needs the operator's word. The server applies the same rule.
  function networkTestView(test) {
    const t = test && typeof test === "object" ? test : {};
    const running = t.job?.status === "running";
    const result = t.result?.matches_plan === true ? t.result : null;
    const outcome = !result ? "" : ["pass", "fail"].includes(result.status) ? result.status : "unverified";
    const recommended = t.applies === true && t.recommended === true;
    const [labelKey, phase] = running ? ["networkTestRunning", "working"]
      : outcome === "pass" ? ["networkTestPassed", "ready"]
      : outcome === "fail" ? ["networkTestFailed", "failed"]
      : outcome === "unverified" ? ["networkTestUnverified", "interrupted"]
      : t.result ? ["networkTestStale", "interrupted"]
      : t.job?.status === "cancelled" ? ["networkTestCancelled", "interrupted"]
      : ["networkTestNone", "idle"];
    return {
      visible: t.applies === true, running, passed: !running && outcome === "pass", canRun: t.can_run === true, recommended, labelKey, phase,
      needsAck: recommended && outcome !== "pass", testedAt: result?.tested_at || "",
      checks: result && Array.isArray(result.checks) ? result.checks : [], vnetCidr: String(result?.vnet_cidr || ""),
      evidence: !running && outcome !== "pass" && Array.isArray(result?.evidence) ? result.evidence : [],
    };
  }
  // Addresses that the test could not reach, without the prefix of the check.
  function blockedHosts(checks) {
    const at = "network:channel:";
    return [...new Set(checks.filter(c => c.status === "fail" && String(c.id).startsWith(at)).map(c => String(c.id).slice(at.length)))];
  }
  // Text about a failed test that a network team can use without this page. Empty when the test left no facts.
  function networkTestReport(net, lang) {
    const facts = net?.evidence || [];
    if (!facts.length) return "";
    const L = (en, ko) => (lang === "ko" ? ko : en);
    const all = kind => facts.filter(fact => fact.kind === kind), one = kind => all(kind)[0] || {};
    const list = value => (Array.isArray(value) ? value.filter(Boolean).join(", ") : "");
    const unread = fact => `${L("could not be read", "읽지 못했습니다")}${fact.error ? `: ${fact.error}` : ""}`;
    const at = new Date(net.testedAt || NaN), clock = date => date.toISOString().slice(0, 19).replace("T", " ");
    const time = () => {
      const offset = -at.getTimezoneOffset(), pad = n => String(n).padStart(2, "0"), size = Math.abs(offset);
      const local = `${clock(new Date(at.getTime() + offset * 60_000))} UTC${offset < 0 ? "-" : "+"}${pad(Math.floor(size / 60))}:${pad(size % 60)}`;
      return offset ? `${local} (${clock(at)} UTC)` : `${clock(at)} UTC`;
    };
    const vnet = one("vnet"), probe = one("probe"), container = one("container"), channels = all("channel");
    const range = list(vnet.ranges) || net.vnetCidr, address = list(probe.addresses) || container.address || "";
    const failed = channels.filter(fact => fact.stage !== "ok"), reached = channels.filter(fact => fact.stage === "ok");
    const stages = {
      "dns-name": L("DNS: the name does not exist for this VNet", "DNS: 이 VNet에서 이름을 찾을 수 없음"),
      "dns-timeout": L("DNS: no answer", "DNS: 응답 없음"),
      tcp: L("TCP 443: the connection was not established", "TCP 443: 연결되지 않음"),
      "tls-silent": L("TLS: TCP 443 connects, but no TLS answer comes back", "TLS: TCP 443은 연결되지만 TLS 응답이 없음"),
      "http-silent": L("HTTPS: TLS works, but no answer comes back", "HTTPS: TLS는 정상이지만 응답이 없음"),
      tls: L("TLS: TCP 443 connects, but TLS fails", "TLS: TCP 443은 연결되지만 TLS가 실패함"),
    };
    const name = fact => `${fact.host}${fact.ip ? ` (${fact.ip})` : ""}`;
    const ms = value => (Number.isFinite(value) ? `${value} ms` : "-");
    const onOff = value => (value === true ? L("on", "켜짐") : value === false ? L("off <- turn it on", "꺼짐 <- 켜야 합니다") : "-");
    const lines = [L("FDAI network test: details for the network team", "FDAI 네트워크 테스트: 네트워크 담당자용 상세 내용")];
    const add = (label, value) => { if (value) lines.push(`${label}: ${value}`); };
    const head = title => lines.push("", `[${title}]`);
    add(L("Test finished", "테스트 종료 시각"), Number.isNaN(at.getTime()) ? "" : time());
    add(L("Source range (FDAI VNet)", "출발지 대역(FDAI VNet)"), range || (vnet.unread ? unread(vnet) : ""));
    add(L("Source address (test container)", "출발지 주소(테스트 컨테이너)"), address);
    for (const route of all("route")) {
      const to = (route.routes || []).map(r => `${r.prefix} -> ${[r.type, r.next_hop].filter(Boolean).join(" ")}`).join(", ") || L("no routes", "경로 없음");
      add(L("Route and next hop", "경로와 다음 홉"), route.unread ? unread(route)
        : route.missing ? L(`the subnet ${route.subnet} has no route table`, `서브넷 ${route.subnet}에 라우팅 테이블이 없습니다`) : `${to} (${route.table})`);
    }
    const dns = list(probe.dns_servers) || list(vnet.dns_servers);
    add(L("DNS servers", "DNS 서버"), dns && `${dns}${vnet.dns_servers && !vnet.dns_servers.length ? L(" (Azure default)", " (Azure 기본값)") : ""}`);

    const other = net.checks.filter(check => ["fail", "unverified"].includes(check.status) && !blockedHosts([check]).length);
    if (failed.length) head(L("Failed addresses, destination port 443", "연결하지 못한 주소, 목적지 포트 443"));
    failed.forEach((fact, i) => {
      lines.push(`${i + 1}. ${name(fact)}${fact.required ? "" : L(", optional", ", 선택")}`,
        `   ${stages[fact.stage] || L(`HTTPS: failed (curl exit ${fact.curl_exit})`, `HTTPS: 실패(curl 종료 코드 ${fact.curl_exit})`)}`,
        `   ${L("Attempts", "시도")} ${fact.attempts ?? "-"} | DNS ${ms(fact.dns_ms)} | TCP ${ms(fact.tcp_ms)} | TLS ${ms(fact.tls_ms)}`);
      if (fact.error) lines.push(`   ${L("Error", "오류")}: ${fact.error}`);
    });
    if (reached.length) lines.push(`${L("Reached", "연결된 주소")}: ${reached.map(name).join(", ")}`);
    if (other.length) {
      head(L("Other failed checks", "그 밖에 실패한 검사"));
      for (const check of other) lines.push(`- ${(lang === "ko" && check.detail_ko) || check.detail || check.label || check.id}`);
    }
    if (all("peering").length) head(L("VNet peering", "VNet 피어링"));
    for (const peer of all("peering")) {
      const side = peer.side === "hub" ? L("Hub side", "허브 쪽") : L("FDAI side", "FDAI 쪽");
      lines.push(`- ${side}: ${peer.unread ? unread(peer) : peer.missing ? L("no peering to the other VNet", "상대 VNet으로 가는 피어링이 없습니다")
        : `${peer.name}, ${peer.state}, ${L("VNet access", "VNet 액세스")} ${onOff(peer.vnet_access)}, ${L("forwarded traffic", "전달된 트래픽 허용")} ${onOff(peer.forwarded_traffic)}`}`);
    }
    if (all("container").length && (container.unread || container.logs_error || !channels.length)) {
      head(L("Test container", "테스트 컨테이너"));
      lines.push(container.unread ? unread(container) : `${container.state || "-"}${container.exit_code == null ? "" : `, ${L("exit code", "종료 코드")} ${container.exit_code}`}`);
      for (const event of container.events || []) lines.push(`- ${event}`);
      if (container.logs_error) lines.push(`${L("Log error", "로그 오류")}: ${container.logs_error}`);
    }

    const has = (...names) => failed.some(fact => names.includes(fact.stage));
    head(L("What to check", "확인할 내용"));
    if (!channels.length) lines.push(L("- No address was tested, because the test container gave no result. This does not show a blocked firewall. See the errors above.",
      "- 테스트 컨테이너가 결과를 내지 못해 주소를 테스트하지 못했습니다. 방화벽이 막았다는 뜻은 아닙니다. 위의 오류를 확인하세요."));
    if (has("tcp", "tls-silent", "http-silent", "tls", "other")) lines.push(L(`- Search the firewall log for source ${range || address}, destination port 443, in the 15 minutes before the test finished.`,
      `- 방화벽 로그에서 출발지 ${range || address}, 목적지 포트 443을 테스트 종료 전 15분 범위로 검색하세요.`));
    if (has("tcp")) lines.push(
      L("- No record: the traffic probably does not reach the firewall. Check the peering, the next hop and the security groups on the path. A default deny rule of the firewall may not write a log, so check that too.", "- 기록이 없으면 트래픽이 방화벽까지 가지 못했을 가능성이 큽니다. 피어링, 다음 홉, 경로의 보안 그룹(NSG)을 확인하세요. 방화벽의 기본 차단 규칙은 기록을 남기지 않을 수 있으니 함께 확인하세요."),
      L("- Denied: allow the whole source range, not only one subnet of it, to the failed addresses on TCP 443.", "- 차단 기록이 있으면 실패한 주소로 가는 TCP 443을 허용하세요. 서브넷 하나가 아니라 출발지 대역 전체를 허용해야 합니다."),
      L("- Allowed, but no connection: check the address translation (SNAT) for this source range and the return route to it.", "- 허용 기록이 있는데도 연결되지 않으면 이 출발지 대역의 주소 변환(SNAT)과 돌아오는 경로를 확인하세요."));
    if (has("tls-silent", "http-silent", "tls")) lines.push(L("- TCP 443 connects, so a port rule alone does not fix these addresses. Check the URL or application filter, exclude the addresses from TLS inspection, and check the packet size (MTU) on the path.",
      "- TCP 443이 연결된 주소는 포트 규칙만으로 해결되지 않습니다. URL 필터나 애플리케이션 필터를 확인하고, 주소를 TLS 검사 대상에서 제외하고, 경로의 패킷 크기(MTU)를 확인하세요."));
    if (has("dns-name", "dns-timeout")) lines.push(L("- DNS: check that the DNS servers above answer this source range and that port 53 (UDP and TCP) to them is open.",
      "- DNS: 위의 DNS 서버가 이 출발지 대역에 응답하는지, 서버로 가는 53번 포트(UDP, TCP)가 열려 있는지 확인하세요."));
    return lines.join("\n");
  }
  // The network list of a reviewed plan, with the address range that the passed test already created.
  function withTestedVnetRange(wl, vnetCidr) {
    const plan = wl?.subnet_plan;
    if (!vnetCidr || !plan?.vnet_enabled || plan.vnet_cidr_resolved !== false) return wl;
    return { ...wl, subnet_plan: { ...plan, vnet_cidr: vnetCidr } };
  }
  // Steps of a running network test. The deploy script signs in and creates the resource group first.
  function networkTestSteps(progress) {
    const ids = ["prepare", ...(Array.isArray(progress?.steps) ? progress.steps : [])];
    const at = Math.max(0, ids.indexOf(progress?.step || "prepare"));
    return ids.map((id, i) => ({ id, state: i < at ? "done" : i === at ? "active" : "pending" }));
  }
  // The plain cause of a stopped installation, as the title of its card.
  const FAILURE_TITLES = {
    executor_timeout: ["The installation took too long", "설치 제한 시간을 넘겼습니다"],
    quota_or_sku_unavailable: ["The Azure quota or VM size is not available", "Azure 할당량이 부족하거나 VM 크기를 쓸 수 없습니다"],
    azure_quota: ["The Azure quota is too low", "Azure 할당량이 부족합니다"],
    azure_policy_denied: ["An Azure Policy blocked the installation", "Azure Policy가 설치를 막았습니다"],
    policy_read_denied: ["An Azure Policy blocked the installation", "Azure Policy가 설치를 막았습니다"],
    rbac_denied: ["This account lacks a required Azure role", "이 계정에 필요한 Azure 권한이 없습니다"],
    rbac_role_assignment_denied: ["This account cannot assign Azure roles", "이 계정은 Azure 역할을 할당할 수 없습니다"],
    entra_app_permission_denied: ["This account cannot register an Entra app", "이 계정은 Entra 앱을 등록할 수 없습니다"],
    azure_provider_registration_denied: ["This account cannot register Azure resource providers", "이 계정은 Azure 리소스 공급자를 등록할 수 없습니다"],
    public_ip_feature_missing: ["The NAT gateway needs a public IP, and this subscription cannot create one", "NAT 게이트웨이에 필요한 공인 IP를 이 구독에서 만들 수 없습니다"],
    azure_rg_creation_denied: ["This account cannot create the resource group", "이 계정은 리소스 그룹을 만들 수 없습니다"],
    azure_network_handoff_required: ["The hub network needs an administrator", "허브 네트워크에 관리자 작업이 필요합니다"],
    azure_private_dns_handoff_required: ["The private DNS zone needs an administrator", "프라이빗 DNS 영역에 관리자 작업이 필요합니다"],
    acr_pull_rbac_propagation: ["The container image could not be downloaded", "컨테이너 이미지를 가져오지 못했습니다"],
    azure_auth_expired: ["The Azure sign-in expired", "Azure 로그인이 만료되었습니다"],
    database_migration_or_auth: ["The database could not be prepared", "데이터베이스를 준비하지 못했습니다"],
    database_readiness_or_migration: ["The database could not be prepared", "데이터베이스를 준비하지 못했습니다"],
    immutable_resource_drift: ["An existing Azure resource has other settings", "기존 Azure 리소스의 설정이 서로 다릅니다"],
    azure_cli_argument_error: ["This Azure CLI version is not supported", "이 Azure CLI 버전으로는 설치할 수 없습니다"],
    private_networking_error: ["The private network could not be configured", "사설 네트워크를 구성하지 못했습니다"],
    aca_managed_environment_network_error: ["The Container Apps network could not be created", "Container Apps 네트워크를 만들지 못했습니다"],
    network_mode_differs: ["The installed FDAI uses another network mode", "설치된 FDAI와 네트워크 모드가 다릅니다"],
    older_release_version: ["The selected version is older than the installed one", "설치된 버전보다 낮은 버전을 선택했습니다"],
    plan_check_failed: ["Azure would refuse this deployment", "이대로는 Azure가 배포를 거부합니다"],
    release_not_installable: ["The selected version cannot be installed", "선택한 버전은 설치할 수 없습니다"],
    console_ingress_ip_restricted: ["This computer cannot open Console", "이 컴퓨터에서는 Console에 접속할 수 없습니다"],
    entra_client_secret_invalid: ["Entra rejected the client secret", "Entra가 클라이언트 시크릿을 거부했습니다"],
    entra_redirect_not_ready: ["The sign-in address is not ready yet", "로그인 주소가 아직 준비되지 않았습니다"],
    transient_in_progress: ["Azure is still working on an earlier request", "Azure가 이전 작업을 아직 처리하고 있습니다"],
    transient_resource_pending_delete: ["Azure is still deleting an earlier resource", "Azure가 이전 리소스를 아직 삭제하고 있습니다"],
    transient_dns_propagation: ["A private address does not resolve yet", "사설 주소를 아직 찾을 수 없습니다"],
    transient_network_or_throttling: ["Azure did not answer in time", "Azure가 제때 응답하지 않았습니다"],
    hub_restarted_during_execution: ["Lifecycle Hub restarted during the installation", "설치 중에 Lifecycle Hub가 다시 시작되었습니다"],
  };
  // The Hub texts tell the reader to click "Resume". The button on the page has a more exact name.
  function withButtonName(value, button, lang) {
    const last = button.charCodeAt(button.length - 1) - 0xac00;
    const particle = last >= 0 && last < 11172 && last % 28 > 0 ? "을" : "를";
    return lang === "ko"
      ? String(value || "").replace(/(?:'권한 반영 확인' → )?'작업 재개'(를)?/g, (_, object) => `'${button}'${object ? particle : ""}`)
      : String(value || "").replace(/click (?:Verify Handoff(?:, then click| and) )?Resume\b/gi, word => `${word.slice(0, 5)} "${button}"`);
  }
  function failureTitle(category, lang) {
    const titles = typeof category === "string" && Object.prototype.hasOwnProperty.call(FAILURE_TITLES, category) ? FAILURE_TITLES[category] : null;
    return titles ? titles[lang === "ko" ? 1 : 0] : "";
  }
  function bootstrapErrorMessage(code, lang) {
    const entry = typeof code === "string" && Object.prototype.hasOwnProperty.call(BOOTSTRAP_ERROR_MESSAGES, code)
      ? BOOTSTRAP_ERROR_MESSAGES[code]
      : null;
    if (!entry) return null;
    return lang === "ko" ? entry.ko : entry.en;
  }
  // Localized hint for a failure diagnosis category (shown above the backend remediation text).
  function failureCategoryHint(category, lang) {
    if (typeof category !== "string" || !category.endsWith("transient_in_progress")) return null;
    return lang === "ko"
      ? "Azure가 이전 작업을 아직 처리 중입니다. 2~5분 기다린 뒤 이어서 진행하세요."
      : "Azure is still processing a previous operation — wait 2-5 minutes and Resume.";
  }
  // Operator-facing view of a cancel/abort/kill_orphan `stop_summary`.
  function describeStopSummary(summary, lang) {
    if (!summary || typeof summary !== "object") return null;
    const ko = lang === "ko";
    const stageTitle = (ko ? summary.in_flight_stage_title_ko : summary.in_flight_stage_title) ||
      summary.in_flight_stage_title || summary.in_flight_stage || "";
    const resources = Array.isArray(summary.likely_resources)
      ? summary.likely_resources
        .filter(r => r && typeof r === "object" && (r.name || r.key))
        .map(r => `${r.name || r.key}${r.resource_type ? ` (${r.resource_type})` : ""}`)
      : [];
    const guidance = (ko ? summary.guidance_ko : summary.guidance) || summary.guidance || "";
    const wait = Number(summary.wait_before_resume_secs);
    return {
      stage: String(stageTitle),
      resources,
      resourceGroup: typeof summary.resource_group === "string" ? summary.resource_group : "",
      guidance: String(guidance),
      waitSecs: Number.isFinite(wait) && wait > 0 ? wait : 0,
    };
  }
  // The deployment waits while the firewall blocks an address that Azure needs to start the apps.
  function firewallWait(logs) {
    const newest = (logs || []).findLast(entry => entry.stage !== "stage");
    const wait = String(newest?.message || "").match(/^the installation waits, because Azure cannot start containers while (.+) is blocked\. Allow TCP 443 to it for (\S+) on the firewall at (\S+)\.(?: .*\((\d+) of (\d+) minutes\))?/);
    return wait ? { hosts: wait[1].split(" ").sort(), range: wait[2], hop: wait[3], left: Math.max(1, Number(wait[5] || 60) - Number(wait[4] || 0)) } : null;
  }
  // Localized lines for `execution.notes` (e.g. AKS completed without a public Console URL).
  function describeExecutionNotes(notes, lang) {
    if (!Array.isArray(notes)) return [];
    return notes.filter(n => typeof n === "string" && n.trim()).map(note => {
      if (note.startsWith("deploy_complete_without_url")) {
        const rt = (note.match(/runtime=([a-z0-9-]+)/i) || [])[1] || "aks";
        return lang === "ko"
          ? `배포가 완료되었습니다(런타임 ${rt}). Console은 공개 HTTPS 인그레스로 노출되지 않습니다. 클러스터 인그레스 또는 kubectl port-forward로 접속하세요.`
          : `Deployment completed (runtime ${rt}). Console is not exposed on a public HTTPS ingress; reach it through the cluster ingress or kubectl port-forward.`;
      }
      const blocked = note.match(/^address_blocked: (\S+): (.*)$/);
      if (blocked) {
        const [, host, effect] = blocked;
        const ko = {
          "Azure cannot start the apps or read their secrets.": "Azure가 앱을 시작하거나 앱의 시크릿을 읽을 수 없습니다.",
          "The Console cannot read names, groups and photos of people, and cannot send approval mail.": "Console에서 사람 이름, 그룹, 사진을 읽거나 승인 메일을 보낼 수 없습니다.",
          "FDAI cannot read or change Azure resources, so the Console stays empty.": "FDAI가 Azure 리소스를 읽거나 바꿀 수 없어 Console이 비어 있습니다.",
          "The Console cannot see or install new versions.": "Console에서 새 버전을 확인하거나 설치할 수 없습니다.",
          "FDAI cannot send its own metrics to Azure Monitor.": "FDAI가 자체 지표를 Azure Monitor로 보낼 수 없습니다.",
        }[effect] || "이 주소가 필요한 기능이 동작하지 않습니다.";
        return lang === "ko" ? `방화벽이 ${host}을(를) 막고 있습니다. ${ko} TCP 443을 허용하면 바로 동작하며, 다시 설치할 필요는 없습니다.`
          : `The firewall blocks ${host}. ${effect} It works as soon as you allow TCP 443; nothing must be installed again.`;
      }
      const model = note.match(/^ai_model_missing: ([a-z_]+): (.*)$/);
      if (model) {
        const [, code, reason] = model;
        const ko = {
          quota: "이 구독과 지역에 남은 모델 할당량이 없습니다. Azure Portal의 Azure OpenAI 할당량 화면에서 늘리거나 쓰지 않는 모델 배포를 지우세요.",
          region: "이 지역은 FDAI가 쓰는 모델을 제공하지 않습니다. 다른 지역에 모델을 만든 뒤 Console에서 연결하세요.",
          dns_zone: "비공개 DNS 영역 privatelink.openai.azure.com이 없어 새 AI 계정의 이름을 찾을 수 없습니다. DNS 영역을 모아 둔 리소스 그룹에 이 영역을 만드세요.",
          network: "모델에 연결할 프라이빗 엔드포인트를 만들지 못했습니다.",
          policy: "Azure Policy가 AI 계정이나 모델 만들기를 막았습니다. 정책 담당자에게 예외를 요청하세요.",
          permission: "모델을 만들거나 접근 권한을 줄 권한이 없습니다.",
          unreadable: "구독의 AI 계정이나 모델 목록을 읽지 못했습니다.",
          existing_only: "기존 모델만 쓰도록 선택했지만 쓸 수 있는 채팅 모델이 없습니다.",
          create_failed: "Azure에서 모델을 만들지 못했습니다.",
        }[code] || "AI 모델을 연결하지 못했습니다.";
        return lang === "ko" ? `AI 모델이 없어 AI 대화가 동작하지 않습니다. ${ko} 해결한 뒤 업데이트를 실행하면 모델이 만들어집니다. Console의 설정 > AI 모델에서 직접 연결해도 됩니다. 상세: ${reason}`
          : `There is no AI model, so AI chat does not work: ${reason}. After you fix this, run an update: it creates the model. You can also connect a model in the Console under Settings, AI models.`;
      }
      return note;
    });
  }
  // Restart-orphan state: a previous Hub's deploy process is still alive (or another Hub holds the lease).
  function orphanDeploymentState(st) {
    const stillRunning = st?.execution?.status === "still_running";
    const locked = stillRunning && st?.error_code === "bootstrap_checkpoint_locked";
    return { stillRunning, locked, canKill: stillRunning && !locked };
  }
  // Phase-2 Entra bind job view (separate from the deploy execution).
  function bindExecutionView(bind, lang) {
    if (!bind || typeof bind !== "object" || typeof bind.status !== "string") return null;
    const ko = lang === "ko";
    const labels = ko
      ? { running: "Entra 연결 진행 중", succeeded: "Entra 연결 완료", failed: "Entra 연결 실패" }
      : { running: "Entra bind running", succeeded: "Entra bind succeeded", failed: "Entra bind failed" };
    const phase = bind.status === "succeeded" ? "ready" : bind.status === "failed" ? "failed" : "working";
    const parts = [bind.job_id, bind.resource_group, bind.dry_run ? (ko ? "드라이런" : "dry-run") : ""].filter(Boolean);
    return {
      status: bind.status,
      phase,
      label: labels[bind.status] || bind.status,
      meta: parts.join(" · "),
      errorCode: typeof bind.error_code === "string" ? bind.error_code : "",
    };
  }
  function formatDurationSeconds(totalSecs) {
    const secs = Math.max(0, Math.floor(totalSecs));
    const hrs = Math.floor(secs / 3600);
    const mins = Math.floor((secs % 3600) / 60);
    const rem = secs % 60;
    if (hrs > 0) return `${hrs}h ${mins}m ${rem}s`;
    if (mins > 0) return `${mins}m ${rem}s`;
    return `${rem}s`;
  }
  function formatIsoHms(iso) {
    if (typeof iso !== "string" || !iso) return "";
    const ms = Date.parse(iso);
    if (Number.isFinite(ms)) {
      const d = new Date(ms);
      const pad = n => String(n).padStart(2, "0");
      return `${pad(d.getHours())}:${pad(d.getMinutes())}:${pad(d.getSeconds())}`;
    }
    const match = iso.match(/T(\d{2}:\d{2}:\d{2})/);
    return match ? match[1] : iso;
  }
  function formatElapsedBetween(startedIso, finishedIso, nowMs = Date.now()) {
    if (typeof startedIso !== "string" || !startedIso) return "";
    const s = Date.parse(startedIso);
    const e = (typeof finishedIso === "string" && finishedIso) ? Date.parse(finishedIso) : nowMs;
    if (!Number.isFinite(s) || !Number.isFinite(e)) return "";
    return formatDurationSeconds(Math.max(0, Math.floor((e - s) / 1000)));
  }

  function mountSetupWizard(options = {}) {
  const root = options.root || document;
  const embedded = Boolean(options.embedded);
  const onNavigate = typeof options.onNavigate === "function" ? options.onNavigate : null;
  const onArchChange = typeof options.onArchChange === "function" ? options.onArchChange : null;
  const onStatusChange = typeof options.onStatusChange === "function" ? options.onStatusChange : null;
  const fetchImpl = typeof options.fetchImpl === "function" ? options.fetchImpl : fetch;
  // Page visibility is read from the real `document.hidden`; tests may inject `options.isHidden`.
  const isDocumentHidden = typeof options.isHidden === "function"
    ? options.isHidden
    : () => typeof document !== "undefined" && document.hidden === true;
  const escapeAttrValue = (val) => {
    const s = String(val ?? "");
    if (typeof CSS !== "undefined" && typeof CSS.escape === "function") return CSS.escape(s);
    return s.replace(/["\\]/g, "\\$&");
  };
  const UUID_RE = /^[0-9a-fA-F]{8}-[0-9a-fA-F]{4}-[0-9a-fA-F]{4}-[0-9a-fA-F]{4}-[0-9a-fA-F]{12}$/;
  const EMAIL_RE = /^[A-Za-z0-9._%+-]+@[A-Za-z0-9.-]+\.[A-Za-z]{2,}$/;
  const isValidConsoleEntraAppId = (val) => !val || UUID_RE.test(val);
  const isValidConsoleOwnerId = (val) => !val || UUID_RE.test(val) || EMAIL_RE.test(val);
  const abortCtrl = typeof AbortController !== "undefined" ? new AbortController() : null;
  const listenerOpts = abortCtrl ? { signal: abortCtrl.signal } : undefined;
  let destroyed = false;
  let consoleAccess = { url: "", busy: false, check: null, browser: "" };
  const en = {
    skip: "Skip to setup", backToHub: "← Installations", local: "Local setup", language: "Language", eyebrow: "INSTALLATION",
    title: "FDAI Setup Wizard",
    intro: "Connect Azure, choose ACA or AKS, and deploy FDAI Console with reviewed launcher defaults.",
    standalone: "This local Hub starts without an FDAI Runtime or PostgreSQL.",
    stepConnect: "Connect Azure", stepTarget: "Choose target", stepReview: "Review & apply", stepReady: "Ready",
    status: "Installation status", refresh: "Refresh status", connecting: "Connecting",
    initializing: "Opening your authenticated setup session...", request: "Request", action: "Action",
    errorCode: "Error code", account: "Connect Azure",
    accountConnectedBadge: "Connected",
    switchAccount: "Switch account",
    authModeLabel: "Azure sign-in method (Deployment identity)",
    authModeAria: "Azure sign-in method",
    authModeUserTitle: "User Entra ID sign-in",
    authModeUserTag: "Recommended · Workstation",
    authModeUserDesc: "Sign in via browser or SSH device code. Your user account is automatically assigned as the initial FDAI Console Owner. The app for Console sign-in is created with your permission.",
    authModeUamiTitle: "VM Managed Identity (UAMI)",
    authModeUamiTag: "Azure VM",
    authModeUamiDesc: "For Azure VMs where interactive az login is blocked. Machine identity handles Azure provisioning; specify a human Console Owner in Step 2. It needs no Entra role: a person who may register apps creates the sign-in app once.",
    uamiGuidanceTitle: "UAMI vs. User Entra ID checklist",
    uamiGuidanceBody: "VM Managed Identity is a machine identity for Azure resource deployment, not a human Entra ID login. In Step 2, enter an Initial Console Owner (Entra email or Object ID), and prepare either a pre-provisioned Entra App ID or a 1-time Entra admin CLI handoff.",
    loginUami: "Connect with VM Managed Identity",
    workingReadonlyNotice: "Deployment is actively running. You are viewing this step in read-only mode.",
    workingReturnProgress: "Return to live progress →",
    navInspectConfig: "Inspect target settings (read-only)",
    navReturnProgress: "Return to live progress",
    permStagesPassedHeading: "✓ Identity & Entra stages completed",
    loginHelp: "Microsoft browser sign-in opens on this machine. You can choose the target subscription in Step 2.",
    loginHelpOneClick: "Connect an account that is already signed in with one click. No browser opens. You can choose the target subscription in Step 2.",
    optionalFieldsTitle: "Optional settings", optionalFieldsHelp: "Tags, release version and Entra app. Every value has a default, so you can leave this section closed.",
    optionalFieldsDefault: "Default values", optionalFieldsCheck: "Check needed",
    workstationAccounts: "Accounts already signed in on this workstation", oneClickLogin: "1-click connect",
    autoConnecting: "Checking the Azure sign-in on this computer...",
    loginHelpConnected: "Signed in with your Azure CLI account. Choose the target subscription in Step 2, or switch to another account or tenant.",
    signInOptions: "Sign-in options",
    tenant: "Azure tenant ID or domain (optional)",
    tenantHelp: "Leave blank to use your active Azure CLI tenant, or enter a tenant ID or domain before signing in.",
    deviceCode: "Use device code sign-in (for SSH or headless terminals without a local browser)",
    managedIdentity: "Sign in with VM Managed Identity (when interactive az login is blocked by policy)",
    managedIdentityId: "User-Assigned Managed Identity Client ID or Resource ID (optional)",
    managedIdentityIdHelp: "Leave blank for a single VM Managed Identity, or enter the User-Assigned Managed Identity Client ID (UUID) / ARM Resource ID.",
    invalidManagedIdentityId: "Enter a valid Managed Identity Client ID (UUID) or ARM Resource ID (/subscriptions/.../userAssignedIdentities/...).",
    invalidTenant: "Enter a valid Azure tenant ID or domain.",
    orderedLifecycle: "ORDERED LIFECYCLE", stagesTitle: "Setup stages",
    login: "Sign in to Azure", accounts: "Refresh active subscription", configure: "Choose deployment target",
    installTargetLabel: "What to deploy", installTargetAria: "Deployment target",
    targetConsoleTitle: "FDAI Management Console", targetConsoleDesc: "Deploy the 3-service FDAI Console stack (ACA or AKS) with same-region PostgreSQL.",
    targetHubTitle: "Always-on Lifecycle Hub (ACA)", targetHubTag: "24/7 Fleet Hub", targetHubDesc: "Deploy fdai-hub as a managed Container App. Supports 2-phase Contributor + Entra Admin handoff.",
    hubOptionsSummary: "Always-on Hub options & optional Entra Operator Auth (Phase 2)",
    hubEntraDeferHint: "Leave Entra fields blank if your Azure Contributor account cannot register Entra apps. Phase 1 deploys safely in fail-closed standby, and Step 4 generates the exact Redirect URI & CLI handoff for your Entra admin.",
    hubAppNameLabel: "Container App name (optional)", hubImageLabel: "Hub container image (empty: newest published image)",
    hubEntraTenantLabel: "Entra Tenant ID (optional)", hubEntraClientLabel: "Entra App Client ID (optional)",
    hubEntraOperatorIdsLabel: "Operator Entra Object IDs (optional, comma-separated)",
    hubHandoffTitle: "Phase 2: Entra Operator Auth Handoff", hubHandoffPending: "Pending Entra binding", hubHandoffBound: "Entra Auth Active",
    hubHandoffDesc: "Your Always-on Lifecycle Hub is running safely in fail-closed standby. Share the Redirect URI or CLI snippet below with your Entra admin, then paste the returned Client ID to enable operator sign-in.",
    hubHandoffDescBound: "Entra operator authentication is bound and active on your Always-on Lifecycle Hub.",
    hubHandoffRedirectLabel: "SPA Redirect URI", hubHandoffScopeLabel: "Required scope",
    copyHubRedirectUri: "Copy Redirect URI", copyHubEntraAdminCli: "Copy Entra Admin CLI",
    hubBindEntraBtn: "Bind Entra Operator Auth",
    openLifecycleHub: "Open Always-on Lifecycle Hub", copyLifecycleHubUrl: "Copy Hub URL",
    targetSubscriptionHelp: "FDAI is installed in this subscription. Changing it clears the pending plan and its checks.",
    targetSubscriptionDefault: "The subscription selected at az login is preselected. Choose another one to install FDAI there; that clears the pending plan and its checks.",
    targetSubscriptionCli: "az login default",
    targetSubscriptionSingle: "This is the only enabled subscription of this account in this tenant. To use another one, get access to it and sign in again.",
    targetSubscriptionLocked: "The retained plan keeps its subscription. Reset setup to choose another one.",
    region: "Azure region",
    regionHelp: "Enter the supported Azure location name for your target, using lowercase letters and digits.",
    regionSelectHelp: "Azure region where compute, VNet, ACR, and PostgreSQL are co-located. Change regions if your subscription lacks SKU or networking quota.",
    cost: "Monthly cost ceiling (USD)", costHelp: "A planning limit, not a billing cap or a cost estimate.",
    workload: "Workload token (optional)",
    workloadHelp: "Leave blank to auto-select a non-colliding name (such as fdai or fdaiboot).",
    approvalMode: "Checkpoint approval mode",
    approvalContinuous: "Continuous non-destructive",
    approvalStepwise: "Review every checkpoint manually",
    approvalModeHelp: "Destructive changes always pause for explicit confirmation.",
    invalidWorkload: "Enter a lowercase alphanumeric workload token (2-12 characters).",
    artifacts: "Installation artifacts", hubMode: "Signed prebuilt images",
    hubHelp: "Default. Verify Release Hub artifacts using an independently trusted public key. No source-build fallback.",
    sourceMode: "Build from a clean source checkout",
    sourceHelp: "Explicit source installation, independent of Release Hub images.",
    publicKey: "Trusted Release Hub public key (Ed25519 PEM)",
    keyWarning: "Verify this public key through an independent trusted channel. Never paste or upload a private key, credential, or secret.",
    keyFile: "Or read a public PEM file (maximum 4 KiB)",
    sourceRoot: "Clean checkout path on this Hub host",
    sourcePathHelp: "Use an absolute local path. The backend verifies the committed source before preparing the plan.",
    baselineTitle: "Existing AKS resource baseline",
    baseline: "The read-only-console runtime profile still deploys the existing AKS infrastructure and its supporting resources. It is not a reduced-cost runtime. Review the actual resources and cost evidence in each plan.",
    prepareHelp: "The launcher fixes these defaults outside the browser. Review the target subscription, runtime, and target resource group, then continue to plan review.",
    prepare: "Next: Review plan →", preparePlanning: "Checking with Azure...", hubImageNewest: "Newest signed Hub image", decision: "YOUR DECISION",
    reviewPreapplyNote: "No Azure resources have been created or modified yet. Deployment starts only after you approve the plan below.",
    reviewTargetSubscription: "Azure subscription", reviewTargetRg: "Target resource group", reviewTargetRegion: "Azure region",
    reviewTargetRuntime: "Runtime & database", reviewTargetEdition: "Edition & artifacts", reviewTargetResources: "Azure resources",
    reviewTargetNetwork: "Network isolation",
    networkAccessLabel: "Network isolation & Private Endpoints",
    networkAccessAria: "Network isolation mode",
    netModePublicTitle: "Public",
    netModePublicDesc: "Standard quick setup. Only ACA self-hosted NFS storage uses a Private Endpoint.",
    netModePrivateBackendsTitle: "Private Backends (PE, recommended)",
    netModePrivateBackendsDesc: "Private Endpoints for ACR, PostgreSQL and Storage, and an internal-only Console. An AKS API server stays public.",
    netModeFullPrivateTitle: "Full Private (Closed Network)",
    netModeFullPrivateDesc: "Private Backends plus a private AKS API server. Requires VPN, Bastion or a peered VNet.",
    privateNetBackendsNotice: "Uses ACR Premium and Private Endpoints, and runs DB migrations inside the VNet. The Console has no public address, so open it from an internal network (VPN, ExpressRoute or a peered VNet) that resolves its private DNS zone.",
    privateNetFullNotice: "Full Private mode deploys Console inside the VNet (ACA internal-only or AKS private cluster). Open it from an internal network (VPN, ExpressRoute or a peered VNet) that resolves its private DNS zone.",
    privateDnsModeLabel: "Private DNS Zones",
    privateDnsAuto: "Auto-create in target resource group",
    privateDnsExisting: "Reuse existing central Private DNS RG",
    privateDnsRgLabel: "Existing Private DNS resource group",
    aiModelLabel: "AI model for chat",
    aiModelAuto: "Use an existing model, or create one (default)",
    aiModelExisting: "Use an existing model only",
    aiModelHelp: "If the subscription has no Azure OpenAI account with a chat model, the installation creates both. You pay only for the tokens you use, plus the Private Endpoint in private modes. Azure can process requests outside the installation region. If a model can't be created, the installation continues without AI chat.",
    observeScopeLabel: "Scope to grant read access",
    observeScopeMg: "Management group (default: root)",
    observeScopeSelected: "Subscriptions and resource groups that I select",
    observeFilterLabel: "Find a subscription or resource group",
    observeListLabel: "Subscriptions and resource groups",
    observeCount: "Selected: {subs} whole subscription(s), {groups} resource group(s)",
    observeShowGroups: "Resource groups ({count})",
    observeWholeSub: "Whole subscription, also later resource groups",
    observeInstallSub: "installation subscription",
    observeInSub: "Included in the whole subscription",
    observeOwnGroup: "FDAI resource group of this installation",
    observeMissing: "Not found. Clear it if the name is wrong.",
    observeNoGroups: "This subscription shows no resource groups to your account.",
    observeNoMatch: "Nothing matches the search.",
    observeSearchBusy: "Reading the resource groups of your subscriptions. This reads Azure and changes nothing.",
    observeSearchDenied: "Your account has no permission to list resource groups. You can still select whole subscriptions.",
    observeSearchFailed: "The resource groups could not be read. Search again, or select whole subscriptions.",
    observeSearchPartial: "Azure returned only part of the list. Use a whole subscription if a group is missing.",
    observeSelectedHelp: "Expand a subscription to select single resource groups.",
    observeInstalledSame: "FDAI is already installed here. This is the scope that it uses now.",
    observeInstalledOther: "FDAI is already installed here with another scope: {scope}. Roles that were already granted stay, also when you narrow the scope. An administrator must remove the ones you no longer need.",
    observeInstalledUnknown: "Setup could not read whether FDAI is already installed here. If it is, check that this scope is not wider than you want.",
    observeWhole: "whole subscription",
    observeScopeSub: "Installation subscription only",
    observeScopeRg: "Resource groups by name",
    observeScopeHelp: "This is the most that FDAI can read. What it monitors is chosen after setup in Console Settings > Monitoring Scope. Only read roles are granted, never permission to change resources. If your account cannot grant a role, setup continues and prints the commands for your administrator.",
    observeMgLabel: "Management group ID (optional)",
    observeMgHelp: "Leave empty for the root management group, which covers every subscription in the tenant.",
    readerGroupLabel: "Read role of the reader identities (up to 20)",
    readerGroupDefault: "One assignment for each identity (default)",
    readerGroupCreate: "New Entra group, one assignment for all",
    readerGroupExisting: "Existing Entra group",
    readerGroupIdLabel: "Object ID of the group",
    readerGroupHelp: "Using a group needs the right to create Entra groups or to add members. Without the right to create one, the installation goes on with one assignment for each identity. Azure can take several hours to apply a group; regular collection works in the meantime. Use a group that is made only for this.",
    observeRgsLabel: "Resource groups (optional)",
    observeRgsHelp: "Names in the installation subscription, separated by commas. Leave empty for the FDAI resource group only.",
    reviewTargetObserve: "Read access",
    reviewTargetAi: "AI model for chat",
    observeReviewNote: "read roles only",
    observeRootMg: "Root management group",
    observeMgNamed: "Management group",
    observeSub: "Installation subscription",
    observeRgOwn: "FDAI resource group",
    observeRgNamed: "Resource groups",
    egressModeLabel: "Outbound path",
    egressChoose: "Choose an outbound path",
    egressUdr: "Hub route (UDR), no public IP",
    egressNat: "NAT gateway, one egress public IP",
    egressExisting: "Keep an existing installation unchanged",
    egressHelpNone: "A private network has no default way out. Choose how it reaches Azure and the Release Hub.",
    egressHelpUdr: "All outbound traffic goes through the hub. No public IP is created.",
    egressHelpNat: "Creates a NAT gateway with one public IP for outbound traffic only. Nothing can connect in through it.",
    egressHelpExisting: "Only for updating an installation that already runs. A new installation is refused.",
    egressNextHopLabel: "Hub load balancer or firewall IP",
    egressNextHopHelp: "Private IPv4 address of the internal load balancer (ILB) or firewall that forwards outbound traffic.",
    hubVnetLabel: "Hub VNet",
    hubVnetLabelOptional: "Hub VNet (optional)",
    nextHopLabel: "Next hop",
    hubSearchAgain: "Search again",
    hubEnterManually: "Enter manually",
    hubNone: "No hub",
    hubChoose: "Select a hub VNet",
    hubSearching: "Searching...",
    hubGateway: "gateway subnet",
    hubNoNextHop: "no next hop",
    hubNotFound: "not in the search results",
    nextHopChoose: "Select a next hop",
    nextHopChooseHub: "Select a hub VNet first",
    nextHopFirewall: "Azure Firewall",
    nextHopLoadBalancer: "internal load balancer",
    nextHopNoneFound: "No next hop found in this VNet. It must be an Azure Firewall, or a Standard internal load balancer with an HA ports rule. Enter the IP address if you know it.",
    hubSearchBusy: "Searching the subscriptions of your account for hub VNets. This reads Azure and changes nothing.",
    hubSearchReady: "VNets found: {count}. VNets with a next hop: {usable}.",
    hubSearchPartial: "Azure returned only a part of the result. If your hub is missing, select Enter manually.",
    hubSearchEmpty: "No VNet found that your account can read. Search again, or enter the values manually.",
    hubSearchSignIn: "Azure needs a new sign-in. Sign in again in Step 1, or enter the values manually.",
    hubSearchDenied: "Your account has no permission to read these subscriptions. Ask for the Reader role, or enter the values manually.",
    hubSearchFailed: "The search did not finish. Search again, or enter the values manually.",
    hubVnetIdLabel: "Hub VNet resource ID",
    hubVnetIdLabelOptional: "Hub VNet resource ID (optional)",
    hubVnetIdHelp: "The hub can be in another subscription. Setup creates the peering on both sides if your account may; otherwise it shows the command for the hub administrator.",
    egressRequired: "Choose an outbound path for the private network.",
    egressHubVnetRequired: "Select the hub VNet, or enter its resource ID.",
    invalidHubVnetId: "Enter a full VNet resource ID: /subscriptions/<id>/resourceGroups/<name>/providers/Microsoft.Network/virtualNetworks/<name>.",
    egressNextHopRequired: "Select the next hop, or enter the private IP address of the hub load balancer or firewall.",
    peeringPickerLabel: "Peering",
    appSubnetLabel: "Subnet for the applications",
    endpointSubnetLabel: "Subnet for the private endpoints",
    subnetNew: "Create a new subnet",
    subnetPickerHelp: "Select a subnet if one was prepared for FDAI. The route table of that subnet stays as it is. A new subnet gets a free range of the VNet.",
    subnetUsed: "In use",
    subnetTaken: "Selected for the other use",
    subnetOtherService: "Used by another service",
    subnetReserved: "Reserved by Azure",
    subnetSmall: "Too small, /{size} is needed",
    peeringNew: "Create a new peering",
    peeringConnected: "Connected",
    peeringNotConnected: "Not connected",
    peeringNone: "The hub has no peering with a VNet in the target subscription and the selected region.",
    peeringChoose: "If you already created the peering, select it. FDAI is then installed into its VNet and resource group.",
    peeringSelected: "FDAI is installed into VNet {vnet} in resource group {group}, over this peering.",
    peeringIncomplete: "One side of this peering is missing or not connected. The network test creates a missing side when Azure allows it.",
    fdaiPeeringNameLabel: "Peering name on the FDAI VNet",
    hubPeeringNameLabel: "Peering name on the hub VNet",
    peeringNameHelp: "Both names are filled in from the VNet names. Change them if your organization uses another rule. Azure cannot rename a peering after it is created.",
    peeringNameFixed: "These are the names of the existing peering. Azure cannot rename them.",
    invalidPeeringName: "Enter a peering name of up to 80 letters, digits, _, . or -. It must start with a letter or digit, and end with a letter, digit or _.",
    reviewPeeringNames: "Peering names",
    invalidEgressNextHop: "Enter one private IPv4 address (10.x, 172.16-31.x or 192.168.x) without a prefix length.",
    checkNetwork: "Check hub connection",
    checkNetworkBusy: "Checking...", checkNetworkAgain: "Check again",
    checkNetworkNow: (seconds, done) => `Reading the hub and Azure · ${seconds}s${done ? ` · ${done} ${done === 1 ? "result" : "results"}` : ""}`,
    checkNetworkCommands: n => `Commands that the Hub ran (${n}, read-only)`,
    checkNetworkHelp: "Reads the hub, peering, address ranges and next hop. It creates nothing. Step 3 tests the live channels.",
    checkFail: "Failed", checkWarn: "Warning", checkUnverified: "Not verified", checkPass: "Passed",
    planReady: "The installation plan is ready", planExpired: "The installation plan has expired",
    planTimeLeft: n => n < 1 ? "Plan valid for less than 1 min" : `Plan valid for ${n} min`, planExpiredAt: at => at ? `Expired at ${at}` : "",
    planExpiredLead: "Create the plan again to continue right away.",
    planExpiredKeep: "Your values stay the same.", planExpiredKeepTest: "Your values and the network test result stay the same.",
    replan: "Create the same plan again",
    runHead: { working: "Installing", workingDry: "The dry run is in progress", failed: n => `The installation stopped at stage ${n}`, failedDry: n => `The dry run stopped at stage ${n}`, failedPlain: "The work did not finish", unverified: "The result could not be verified", handoff: "One administrator task is needed", stopped: "You stopped the installation", stoppedDry: "You stopped the dry run", orphan: "An earlier installation is still running", done: "The installation is complete" },
    runKeeps: "You can close this window. Keep the Hub program running.", runKeepsDry: "The dry run does not change Azure.",
    runDone: (n, total) => `${n} of ${total} stages complete`, runNoChange: "0 Azure changes", runNow: "Now:", runElapsed: time => `${time} elapsed`,
    runUpdated: sec => sec <= 1 ? "just updated" : `updated ${sec}s ago`,
    runStop: "Stop the installation", runStopDry: "Stop the dry run", runKeep: "Continue the installation", runKeepDry: "Continue the dry run",
    runStopAsk: "Stop the installation?", runStopAskDry: "Stop the dry run?",
    runStopText: n => `The Azure resources created so far stay, and they continue to cost money. ${n ? `You can continue from stage ${n} later.` : "You can continue later."}`, runStopTextDry: "The dry run did not create anything in Azure.",
    runWord: { failed: "Stopped", handoff: "Waiting for admin", stopped: "Stopped" },
    failPlain: "The installation did not finish", failUnverified: "The last check did not finish",
    runSkips: n => n === 1 ? "The completed stage is only checked, then skipped." : `The ${n} completed stages are only checked, then skipped.`,
    runRestored: "The Hub kept this progress after a restart.",
    runUpgraded: (from, to) => `Hub version ${from} saved this progress. The current version ${to} continues it.`,
    resumeFrom: n => `Resume from stage ${n}`, resumeStopped: "Continue the installation", resumeDry: "Run the dry run again", resumeUnchecked: "Continue without the check",
    stoppedTitle: n => n ? `You can continue from stage ${n}` : "You can continue the installation", stoppedTitleDry: "You can run the dry run again",
    stoppedCost: "The Azure resources created so far remain and cost money.", stoppedWait: sec => `If you stopped just now, wait about ${Math.max(1, Math.round(sec / 60))} min first.`,
    handoffWaits: n => n ? `The installation waits at stage ${n}.` : "The installation waits.", handoffKeeps: n => n === 1 ? "The completed stage stays as it is." : `The ${n} completed stages stay as they are.`,
    handoffStepCommand: "Give this command to an administrator", handoffRole: role => `Required role: ${role}`, moreGuidance: "More information",
    copyCommand: "Copy the command", recoveryNote: "Inspect the saved state, reset the setup", refCreated: "Created resources",
    readyFinished: (at, took) => [at && `Finished at ${at}`, took && `took ${took}`].filter(Boolean).join(" · "),
    readyStart: "Open Console to get started", readyStartHub: "Your Lifecycle Hub is ready", readyTasks: n => n === 1 ? "One task is left" : `Do ${["", "", "two", "three", "four"][n] || n} things to get started`,
    readyOpenTitle: "Open Console", readyOpenPrivate: "This is a private installation, so the address opens only from your internal network or VPN.", readyOpenPublic: "Sign in with your company account.",
    accessAgain: "Check again", accessCopyRequest: "Copy the request for the network team",
    readyOpenAllowed: list => `The address opens only from the allowed addresses (${list}). Other addresses get error 403.`,
    readyRecord: "Installation record", readyRecordNote: n => `${n} stages complete · times and log`, consoleDnsLinkTitle: "Connect the private address to the hub network",
    wlUsed: "Plan used for this installation",
    sumPlace: "Location", sumNetwork: "Network", sumVersion: "Version", sumSubscription: "Subscription",
    sumRange: { none: "Address range is chosen automatically", udr: "Hub route, no public IP", nat: "NAT gateway", existing: "Existing network", public: "Public access" },
    checksHeading: "Before you deploy", checksSkipAll: "You can skip these and deploy now", checksSkipDry: "You can skip the dry run",
    tagRecommended: "Recommended", tagOptional: "Optional",
    prereqHeading: "Prerequisites", prereqMore: "Show the items",
    prereqFix: n => `${n} to correct`, prereqReview: n => `${n} for an administrator to check`,
    prereqFixHelp: "The installation stops until you correct the values in Step 2.",
    prereqReviewHelp: "An administrator handles each item once. You can run the commands that are shown now. For an item without a command, the deployment pauses at that stage and shows the command.",
    networkTestRunning: (at, all) => `Testing · step ${at} of ${all}`,
    networkTestPassed: (ok, other) => other ? `Passed · ${ok} working · ${other} to note` : `Passed · all ${ok} working`,
    networkTestFailed: n => n ? `Cannot reach ${n} ${n === 1 ? "address" : "addresses"}` : "Failed",
    networkTestFixFirst: "Correct the setup first", networkTestLive: "Steps and log",
    networkTestApprove: "Confirm and start the test",
    networkTestAsk: (rg, sub) => `This creates network resources and a temporary container in the resource group ${rg} under the subscription ${sub}. It can incur cost.`,
    copyFirewall: "Copy firewall addresses", copyBlocked: "Copy blocked addresses", networkDetailTitle: "Details for the network team", copyNetworkDetail: "Copy the details", downloadExcel: "Download Excel",
    dryRunHelp: "Asks Azure whether it accepts the planned resources: policies, names, region, sizes, quota, database and release. Nothing changes. The deployment starts with the same check.",
    dryRunStart: "Start the dry run", dryRunAgain: "Run again", dryRunClean: "No problem · 0 Azure changes", dryRunNotes: count => `${count} to look at · 0 Azure changes`, dryRunResults: count => `What was checked (${count})`, dryRunStale: "Inputs changed since the last run",
    deployHeading: "Deployment", deployOpen: "Deploy", deployAnyway: "Deploy anyway",
    deployDesc: (n, time) => [n ? `Creates ${n} Azure resources.` : "Creates the Azure resources.", time ? `Takes ${time}.` : "", "You can stop it and continue later."].filter(Boolean).join(" "),
    deployWaitTest: "You can deploy when the test ends. To deploy now, stop the test.", deployWaitPlan: "You can deploy after you create the plan again.",
    deployUntested: "The network has not been tested. The deployment tests it while it installs, and waits up to 1 hour if the firewall blocks an address that Azure needs to start the apps.",
    deployUnproven: "The test could not prove the network. The deployment tests it again, and waits up to 1 hour if the firewall blocks an address that Azure needs to start the apps.",
    deployLikelyFails: "This deployment will probably fail. Correct the problem above first.",
    deployAsk: "Start the deployment?", deployAskUntested: "Deploy without the network test?", deployAskUnproven: "Deploy with an unproven network?", deployAskFails: "Deploy with a known problem?",
    deployAskUntestedRisk: "The deployment tests the network while it installs. If the firewall blocks an address that Azure needs to start the apps, it waits up to 1 hour and continues by itself after you allow it. The test takes about 2 minutes and finds this now.",
    deployAskText: (rg, region, sub, n) => `This creates ${n ? `${n} real resources` : "real resources"} in the resource group ${rg} (${region}) under the subscription ${sub}. It incurs cost.`,
    deployTestFirst: "Test first", approveUntested: "Deploy without the test",
    installationReport: "Report this installation to the Release Hub",
    installationReportNote: hub => `When the installation is done, the subscription ID, version, region, and a hash that tells installations apart go to ${hub}. Later updates keep your choice.`,
    installationSerialOpen: "Enter a customer installation serial (optional)",
    refSettings: "All settings", refSettingsNote: "Subscription, region, tags, read access, AI model",
    documentHeading: "Network document", documentTag: "Recommended before the installation",
    documentHelp: "Give it to the network team first. It holds the architecture diagram, every address to open for the installation, the operation and the updates, the DNS settings and the permissions, so one firewall request is enough. You can also install without it.",
    documentCopy: "Copy the firewall request", documentDownload: "Download the document",
    documentRange: "The IP range of the VNet is not set yet, so it is missing in the request. Enter it in step 2 first.",
    documentFeatures: "Choose what you will connect", documentFeaturesCount: n => `${n} chosen`,
    documentFeaturesHelp: "Only the addresses of the chosen features go into the request. Choose what you plan to use later too, because each further opening takes its own request.",
    refNetwork: "Network diagram and firewall list", refRules: n => `${n} rules`, refNames: n => `${n} resources`,
    networkTestHeading: "Network test",
    networkTestHelpRecommended: "Finds the addresses that your firewall blocks, before you deploy. The deployment uses the network that the test creates.",
    networkTestHelpOptional: "Creates the VNet and NAT gateway, then reaches the required addresses from a temporary container. The result cannot prove the NAT path itself.",
    networkTestBlocked: "Fix the failed checks below in Step 2 before you test the network. Nothing was created.",
    networkTestAfter: {
      time: "about 2 to 5 min", run: "Test the network again",
      help: resume => `A firewall that blocks a required address can cause this stop. The installation record and "${resume}" stay as they are.`,
      blocked: "If you resume now, the installation can stop at the same stage again. Allow outbound TCP 443 to these addresses on the firewall, check that it translates the VNet range (SNAT), then test again.",
      passed: resume => `Every required address can be reached. Follow the guidance above, then select "${resume}".`,
    },
    preflightChecking: "Checking the values that you entered. This can take up to a minute.",
    preflightCheckingPill: "Checking",
    namingTokenInvalid: fields => `${fields}: use only English letters and digits.`,
    networkTestNeedsLive: "This server cannot create resources, so the network cannot be tested here. Restart it with FDAI_BOOTSTRAP_EXECUTE=1 to run the test.",
    networkTestRun: "Start the test",
    networkTestAgain: "Test again",
    networkTestResults: "Test results", networkTestResultsLive: "Results so far",
    connectionRestored: seconds => `The connection to the Hub is back after ${seconds} seconds.`,
    networkTestStep: { prepare: "Check sign-in and the resource group", hub: "Check the hub, peering permission and next hop", vnet: "Create the VNet", peering: "Connect the VNet to the hub", route: "Set the outbound route", subnets: "Create the subnets", probe: "Start a temporary container inside the VNet", channels: "Reach every required address from inside (up to 3 minutes)", cleanup: "Remove the temporary container" },
    referenceMark: "For reference",
    dryRunLivePreparing: "Preparing the plan…",
    networkTestStop: "Stop the test",
    networkTestNone: "about 2 min", networkTestStale: "Inputs changed: test again", 
    networkTestUnverified: "Not proven", networkTestCancelled: "Stopped",
    applyNewNetworkPlan: "Open setup with this network mode",
    privatePlanNeeded: "Choose an outbound path, then create a new plan.",
    consoleAllowedCidrsLabel: "Console HTTPS allowlist CIDRs (optional)",
    consoleAllowedCidrsHelp: "Leave empty unless strict IP allowlisting is required (Console is already protected by Entra ID). If set, enter your browser/office public egress IP — never a Jumpbox VM IP or private VNet CIDR, or outside browsers will see HTTP 403 RBAC: access denied.",
    consoleIpAllowlistTitle: "Console HTTPS IP allowlist active",
    consoleIpAllowlistDesc: "Only browsers from the allowed public CIDR(s) below can open Console. Browsers from other IPs receive HTTP 403 'RBAC: access denied' from Azure Container Apps Envoy (an IP filter, not an Entra/Azure RBAC error). Use the CLI below to inspect, add your browser's public IP, or remove the restriction:",
    copyConsoleIpAllowlistCli: "Copy IP allowlist CLI",
    invalidPrivateDnsRg: "Enter a valid existing Azure resource group name for Private DNS Zones.",
    invalidAllowedCidrs: "Enter comma-separated public IPv4 CIDRs (e.g. 203.0.113.0/24). Private/VNet CIDRs (10.x, 172.16-31.x, 192.168.x) are not allowed.",
    aksPrivateCidrTooSmall: "AKS Private Endpoint mode requires a VNet CIDR of /24 or larger (e.g. 10.42.0.0/24).",
    reviewTechSummary: "Technical details & verification digest", railResourceGroup: "Resource group", reviewTargetVnet: "Virtual Network (VNet)", vnetAutoName: "Auto-generated", vnetAutoCidr: "Auto free /24", vnetSectionTitle: "FDAI VNet", vnetNameLabel: "FDAI VNet name", vnetModeAuto: "Auto-created", vnetModeCustom: "Custom VNet", vnetCidrLabel: "FDAI VNet range (CIDR, optional)", vnetCidrHelp: "Leave empty and the installation assigns a free /24 automatically, or enter a private IPv4 CIDR (/16 to /25). It is hard to change after the installation.", vnetHelp: "Auto-named from your organization prefix or Microsoft CAF. Edit to override.", invalidVnetCidr: "Enter a private IPv4 CIDR from /16 to /25 (e.g. 10.42.0.0/24).", reservedVnetCidr: "Azure reserves 172.30.0.0/16 and 172.31.0.0/16. Enter another range (e.g. 10.42.0.0/24).", vnetCidrInUse: "{cidr} is already used by VNet {vnet}, which is connected to the selected hub. Enter another range{example}.", vnetCidrInUseExample: ", for example {free}", invalidVnetName: "Use letters, digits, - _ . only (max 64).",
    orgPrefixCardTitle: "Organization (Prefix) & Resource Naming", namingBadgeCaf: "CAF Default", namingPresetsAria: "Naming convention presets", namingPresetCaf: "CAF Default", namingPresetOrg: "Org Standard", namingPresetTemplate: "Custom Template", namingEnvLabel: "Environment (optional)", openNamingDetails: "Templates & all resource names ▾", namingExportBtn: "Export JSON", namingImportBtn: "Import JSON", namingSystemShortLabel: "System short (optional)", namingDelimiterLabel: "Delimiter", delimHyphen: "Hyphen (-)", delimUnderscore: "Underscore (_)", delimNone: "None", namingTemplatesTitle: "Custom pattern templates (token order per resource category)", namingTokensLabel: "Insert token:", tplDefaultLabel: "Default resources (RG, VNet, DB, AKS, UAMI, LAW)", tplSubnetLabel: "Subnets (ACA, PE, AKS)", tplContainerAppLabel: "Container Apps & Jobs (max 32 chars)", tplAlphanumericLabel: "Alphanumeric only (ACR, Storage)", namingColLen: "Len",
    namingSectionTitle: "Resource naming convention & pre-creation name preview", namingModeCaf: "Standard CAF (default)", namingModeCustom: "Custom organization pattern", namingResetOverrides: "Reset manual edits", namingPatternHint: "Default enterprise pattern: [org]-[system]-[type]-[role]-[env]-[workload]-[mgmt]-[zone] (empty tokens omitted; hyphens stripped automatically for ACR, Storage Account, and AKS Node Pool).", namingOrgLabel: "Organization / Prefix", namingSystemLabel: "System code", namingWorkloadLabel: "Workload code", namingMgmtLabel: "Management code", namingZoneLabel: "Network zone (optional)", namingPrefixLabel: "Extra prefix (optional)", namingPostfixLabel: "Postfix (optional)", namingTypeCodesTitle: "All other resource abbreviations (rg, vnet, cr, psql, cae, ca, caj, log, ...)", namingAbbrTitle: "Resource abbreviations", namingAbbrAll: "All abbreviations ▾", namingAbbrHelp: "The short word for the resource type in every name. A change here updates all names of that type.", namingAbbrSubnet: "Subnet", namingAbbrPsc: "Private Service connection", namingAbbrStorage: "Storage account", namingAbbrOffer: (from, to, count) => `You changed the abbreviation "${from}" to "${to}". Use "${to}" for the other ${count} ${count === 1 ? "name" : "names"} of this type too?`, namingAbbrApply: "Use for all", namingAbbrKeep: "Only this name", namingPreviewHeading: "Planned Azure resource names (editable before creation)", namingColResource: "Resource", namingColName: "Planned name", namingColStatus: "Check", namingColSource: "Source", reviewPlannedHeading: "Names of the resources to create", reviewPlannedHelp: "Verify every exact Azure resource name below before approving creation. These names are locked into the plan digest.", invalidNamingToken: "Use lowercase letters and digits only (prefix/postfix may include '-').", invalidPlannedNames: "One or more planned resource names violate Azure naming rules.",
    resourceGroupLabel: "Target resource group",
    resourceGroupHelp: "Auto-generated by default and created automatically if absent. Edit anytime to use a custom or existing resource group name.",
    rgModeAuto: "Auto-created if absent", rgModeCustom: "Custom · created if absent", rgResetAuto: "Reset default",
    invalidResourceGroup: "Start with a letter or digit; use 1-90 chars of A-Z, 0-9, '.', '_', '-', '(', ')', without ending in '.' or containing '..'.",
    navPrev: "Previous", navNext: "Next", navPrevConnect: "Previous: Connect Azure", navPrevEditTarget: "Previous: Edit target",
    navPrevInspect: "Previous: View deployment", navNextTarget: "Next: Choose target", navNextReady: "Next: Installation ready",
    navLockedWorking: "Step navigation is locked while deployment is running.",
    reviewId: "Review", digest: "Plan digest", expires: "Expires",
    installationSerial: "Customer installation serial (optional)",
    installationSerialNote: "Sends the approved tenant and subscription to the Release Hub for enrollment, not license activation.",
    reviewTargetTenant: "Azure tenant", approveLive: "Confirm and deploy", decline: "Cancel plan", recovery: "Other ways",
    recoveryHelp: "To change the target or region, reset setup, stop Bootstrap, and restart with reviewed launcher options. Requests are never automatically replayed.",
    inspect: "Inspect the saved state", resume: "Resume", reset: "Reset setup", readyTitle: "The installation is complete",
    
    openConsole: "Open FDAI Console",
    copyConsoleUrl: "Copy the address", copiedConsoleUrl: "Copied!",
    consoleUnavailable: "A safe HTTPS Console destination is unavailable. Inspect the deployment before continuing.",
    targetSubscription: "Target subscription", bindExecTitle: "Phase-2 Entra bind (separate job)",
    orphanRunningTitle: "A previous deployment is still running",
    orphanRunningHelp: "A deploy script started before this Lifecycle Hub restarted is still running. Resume is disabled until it finishes or you stop it.",
    orphanLockedHelp: "Another Lifecycle Hub process still owns this deployment checkpoint. Use that Hub, or stop it, before resuming here. Resume is disabled.",
    killOrphanBtn: "Stop orphaned deployment",
    killOrphanPrompt: "Type STOP to terminate the orphaned deploy script (SIGTERM, then SIGKILL after a grace period):",
    killOrphanConfirmBtn: "Confirm stop",
    stopSummaryResources: "Resources in progress when it stopped",
    stopSummaryStage: "In-flight stage", stopSummaryNoStage: "No stage was in flight.",
    reviewPolicyOverrides: "Azure Policy-derived deploy options",
    reviewPolicyOverridesHelp: "These options are appended to the deploy command because of your Azure Policy assignments. Approving the plan approves them.",
    executionNotesTitle: "Completion notes",
    runWaitTitle: "Waiting for your firewall",
    runWaitText: (hosts, range, hop, left) => `The firewall at ${hop} blocks ${hosts}. Allow TCP 443 from ${range} to these addresses. The installation then continues by itself, usually within 2 minutes. It waits ${left} more minutes.`,
    next: "Review, apply, verify",
    nextReview: "Review the actual plan, immutable digest, scope, and confirmation.",
    nextApply: "Approve each stage separately and follow its reported progress.",
    nextVerify: "Open Console only after authoritative readiness verification.",
    disconnect: "You can reconnect to observe the same job. Closing this page does not cancel it or submit another installation.",
    scope: "Installation scope",
    enrollment: "Installation does not enroll this target in managed lifecycle or prove managed-lifecycle readiness.",
    offline: "Offline installation is not supported in this screen. The existing signed offline CLI workflow remains unchanged.",
    footer: "Local session. Explicit approvals. Verified outcomes.",
    licenseNote: "FDAI is provided under the Business Source License 1.1. Production use requires a commercial license from the FDAI contributors.",
    licenseLink: "License text",
    idle: "Not started", working: "Working", reviewPhase: "Approval required", ready: "Verified ready", unverified: "Readiness not verified", dryRunVerified: "Dry-run verified",
    dryRunHeading: "Dry run", 
    dryRunPolicyUnknown: "Azure did not let this account test the resource group against Azure Policy, so a policy can still stop the installation. If that happens, this page shows the reason and you can continue from the same stage.",
    wlDisclosureTitle: "Network, Private Endpoint & Firewall Whitelist Preview",
    dryRunEnableLiveHint: "To deploy live Azure resources from this Hub, restart the server with live execution enabled:",
    dryRunViewLogs: "Show the log", dryRunEditTarget: "Edit deployment target",
    copyCmd: "Copy", copiedCmd: "Copied!",
    blocked: "Blocked", failed: "Failed", interrupted: "Interrupted", disconnected: "Status unavailable",
    observed: "Last checked", network: "Cannot contact the local Hub. No request was automatically retried. Refresh status before taking another action.",
    uncertain: "The request response was lost. Its outcome is unknown. Refresh status or inspect the retained state before resuming; do not submit another installation.",
    auth: "Setup authentication failed. Reopen setup from the Hub launcher to establish a local session.",
    invalid: "The Hub returned an invalid status. No action is available until a valid status is received.",
    requestFailed: "The Hub rejected the request. Refresh status and inspect the reported problem.",
    railEdition: "Edition", editionLabel: "Console Edition",
    releaseVersionLabel: "Release version",
    releaseVersionLatest: "Latest published (auto)",
    releaseVersionHelp: "Defaults to the highest SemVer release on Release Hub. Select another version if needed.",
    editionLite: "Lite · Observe & Alert (Free, watermark-free)",
    editionStandard: "Standard SRE (Signed entitlement or Trial watermark)",
    editionEnterprise: "Full Enterprise (All 8 domains, signed entitlement)",
    editionRoleSre: "Role: SRE Agent", editionRoleChange: "Role: Change Management",
    editionRoleSecurity: "Role: Security Watch", editionRoleFinops: "Role: FinOps & Cost",
    editionLiteHint: "Lite runs freely without a trial or watermark when all enabled panels stay inside the Lite allowlist.",
    editionSignedHint: "Non-Lite editions require an upstream Ed25519 entitlement signature; otherwise Console shows the Trial watermark. The 30-day Trial starts only when the resource group does not exist at the first run; an existing one gets no Trial.",
    stencilFileLabel: "Optional Stencil profile JSON (<= 256 KiB):",
    preflightTitle: "Preflight checklist", preflightRefresh: "Re-check",
    diagnosticsTitle: "Live diagnostics & rollback guard",
    logAll: "All", logWarn: "Warn", logError: "Error",
    copyDiagnostics: "Copy masked JSON", copiedDiagnostics: "Copied!",
    viewLogs: "View logs",
    supportLogTitle: "Install diagnostic logs",
    supportLogMaskDefault: "Auto-masked",
    supportLogClose: "Close",
    supportLogFormatAria: "Log format",
    supportLogFormatText: "Summary (Text)",
    supportLogFormatJson: "Structured JSON",
    supportLogRefresh: "Refresh",
    supportLogCopy: "Copy masked log",
    supportLogCopied: "Copied!",
    supportLogCopyFailed: "Copy failed — select text manually",
    supportLogLoading: "Loading masked install logs...",
    installLogTitle: "Stored log of the newest run", installLogReport: "Download report", installLogFull: "Download complete log",
    installLogNote: "These files have no secrets, but they contain the real names and addresses. Give them only to people who may see your environment.",
    installLogMissing: "No installation has run on this Hub yet.",
    supportLogUnavailable: "Unable to load diagnostic logs right now. Refresh status and try again.",
    noDiagnosticLogs: "No log lines yet.",
    groupTarget: "What to deploy", groupTargetHelp: "The subscription, runtime and database.",
    globalNamesChecking: "Checking in Azure whether the global names are free...",
    globalNamesFree: n => `${n} names that must be unique in Azure can be used.`,
    globalNamesBlocked: "Azure cannot create these names. Change them before you create the plan.",
    globalNamesUnknown: "Azure did not answer whether the global names are free. The plan can continue.",
    globalNamesEdit: "Change the name", globalNameInUse: "✕ In use", globalTag: "Global", globalTagOk: "Global · usable", globalTagBlocked: "Global · in use",
    namesRestored: "These are the names and region of your last plan.", namesForget: "Use the defaults",
    namesSavedHint: "The Hub saves the names and region when you create the plan, and fills them in again after you reinstall the Hub.",
    groupNaming: "Names and region", groupNamingHelp: "Where the resources go and how they are named.",
    groupNetwork: "Network", groupNetworkHelp: "The FDAI VNet, who can reach the Console and how outbound traffic leaves.",
    groupAccess: "Edition and access", groupAccessHelp: "What the Console offers, what it can read, and who owns it.",
    groupDetails: "Details", groupDetailsHelp: "Defaults work as they are. Open a row only when you need it.",
    liveLogTitle: "Live log", liveLogOn: "Live", liveLogOff: "Ended", liveLogFollow: "Jump to the newest line ↓",
    liveLogLast: ago => `last line ${ago} ago`, 
    reviewTargetTime: "Estimated time",
    estAbout: n => n < 1 ? "under 1 min" : `about ${n} min`, estAtLeast: n => `at least ${n} min`,
    estLeft: n => n < 1 ? "under 1 min left" : `about ${n} min left`, estLeftAtLeast: n => `at least ${n} min left`,
    estOver: "longer than estimated", estNone: "No measured time yet for this configuration.",
    estBasis: "Measured in one real installation. Your network and the Azure load change it.",
    estOpen: names => `No measured time yet for: ${names}.`,
    stageOf: (n, total) => `stage ${n} of ${total}`, startedAt: time => `started ${time}`,
    logSource: {
      finalize: "Installation log",
      execute: "Installation", stage: "Installation", resume: "Resume", abort: "Stop", cancel: "Stop", kill_orphan: "Stop",
      prepare_network: "Network test", network: "Network", login: "Azure sign-in", accounts: "Azure account", providers: "Resource providers",
      install: "Installation target", checkpoint: "Saved progress", configure: "Settings", plan: "Plan", decision: "Approval", inspect: "Check", reset: "Reset", bind_hub_entra: "Entra setup", browser: "This page",
    },
    supportLogMaskNote: "Secrets are redacted and customer identifiers (subscription/tenant IDs, emails, IPs, resource names) are pseudonymized per session (e.g. sub#a1b2) so you can safely review and copy this log for troubleshooting.",
    rollbackGuide: "Rollback checklist", 
    rollbackPlanTitle: "Non-destructive rollback checklist", 
    failureErrorDetailTitle: "Azure error message",
    handoffPhase: "Waiting for admin handoff",
    verifyHandoff: "Check and continue", verifyingHandoff: "Verifying...",
    
    consoleEntraAppIdLabel: "Pre-provisioned Entra App ID (optional · for split-privilege customers)",
    consoleEntraAppIdHelp: "Leave empty to create/reuse the Entra Easy Auth app automatically. If your Entra administrator pre-created an app and added you as owner, paste its Application (client) ID here to avoid an Entra handoff pause.",
    invalidConsoleEntraAppId: "Enter a valid UUID for the pre-provisioned Entra Application (client) ID.",
    consoleOwnerIdLabel: "Initial Console Owner",
    consoleOwnerIdHelp: "Your signed-in account is assigned automatically. To assign someone else, enter their email or Entra Object ID. If you clear this field, your signed-in account becomes the Owner.",
    consoleOwnerIdHelpMi: "You are signed in with a VM managed identity. Enter the email or Entra Object ID of the person who will be the Owner. If you leave this field empty, you must grant the role after deployment.",
    consoleOwnerChecking: "Checking the account...",
    consoleOwnerFound: "Found: {name}",
    consoleOwnerNotFound: "This account is not in the tenant. Check the email, or enter the Entra Object ID.",
    consoleOwnerAmbiguous: "More than one account uses this email. Enter the Entra Object ID.",
    consoleOwnerUnknown: "Your account cannot look up this user. The deployment checks it again.",
    invalidConsoleOwnerId: "Enter a valid Entra user Object ID (UUID) or email address (e.g. admin@contoso.com).",
    consoleOwnerHandoffTitle: "Give the Owner role to the first administrator",
    consoleOwnerHandoffDesc: "A VM managed identity installed FDAI, so there is no administrator yet. An Entra administrator runs this command once.",
    consoleOwnerPlaceholderHint: "Replace <USER_OBJECT_ID> with the object ID of the person who becomes the administrator.",
    consoleSignInSetupTitle: "Finish the Console sign-in setup",
    consoleSignInMissingDesc: "Everything else is installed. The account that installed FDAI may not register a sign-in app, so nobody can sign in to Console yet. Give the command to a person who may register apps in Microsoft Entra ID: Cloud Application Administrator, Application Administrator or Global Administrator. The managed identities need no such role. After the command has run, add the sign-in here. You can also come back later: this page keeps the state.",
    consoleSignInApply: "Add the sign-in",
    consoleSignInSetupDesc: "The identity that installed FDAI cannot read or change the Entra app. Nobody can sign in to Console until an Entra administrator runs the command below once: it sets the sign-in address, the app roles, and the first Owner. If the command already ran for this installation, no further action is needed.",
    consoleSecretExpiry: "The client secret for Console sign-in expires one year after it was created, and then nobody can sign in. Renew it before that. The installation guide has the steps under \"Renew the client secret for Console sign-in\".",
    consolePendingAccessTitle: "Give FDAI the missing permissions",
    consolePendingAccessHelp: "The installing account may not assign roles, so FDAI is running without the permissions below. Until they are there, resources, cost, alerts or logs of these scopes are missing in the Console. Send the commands to an administrator who may assign roles. Nothing has to be installed again.",
    consoleDnsLinkHelp: "The installer could not link this zone to the hub VNet, so the address does not open from networks behind the hub yet. An administrator of the hub VNet runs this command once.",
    
    resourceTagsLabel: "Azure resource tags (optional)",
    resourceTagsHelp: "Comma-separated key=value tags applied to the resource group and created Azure resources (required when Azure Policy enforces tags).",
    invalidResourceTags: "Enter tags as comma-separated key=value pairs with non-empty keys and values (e.g. env=prd, service=fdai).",
    applyDetectedTags: "Prefill detected tags",
    reviewTargetTags: "Azure resource tags",
    recoveryTagsLabel: "Required Azure tags (key=value, comma-separated)",
    recoveryTagsHelp: "Adjust the tags below and click Apply changes & continue to retry without resetting.",
    recoveryTagsIncomplete: "Enter non-empty values for every required tag (e.g. env=prd, service=fdai) before continuing.",
    recoveryEntraAppIdLabel: "Enter the app ID that the command prints",
    recoveryRegionLabel: "Allowed Azure region",
    recoveryRegionHelp: "Choose an Azure region permitted by policy, then continue without resetting your setup.",
    recoveryNetworkLabel: "Network isolation mode",
    recoveryNetworkHelp: "A private network needs an outbound path, so choosing one opens the setup form for a new plan.",
    applyContinueResume: "Apply changes & continue",
    applyContinueDryRun: "Apply changes & re-run dry-run",
    dryRunPolicyPhase: "Dry-run policy adjustment needed",
    dryRunStoppedPhase: "Dry run stopped: correct the setup",
    
    
    
    
    
    failureHandoffTitle: "Run this command with a privileged account", copyFailureHandoff: "Copy privileged CLI commands",
    abortCancelBtn: "Cancel",
    tooLarge: "The request exceeds 16 KiB. Shorten the supplied input.",
    tooLargeAction: "The request exceeds 300 KiB. Shorten the supplied input or use a smaller Stencil JSON file.",
    invalidKey: "Provide only a public PEM key, no larger than 4 KiB. Private keys and credentials are not accepted.",
    invalidCost: "Enter a positive whole-number monthly cost ceiling in USD.",
    keyRead: "The public key file could not be read. Choose a readable public PEM file.",
    themeToggle: "Dark / Light",
    railRuntime: "Runtime", railSubscription: "Subscription", railRegion: "Region", railArtifacts: "Artifacts",
    notConnected: "Not connected", signInFirst: "Sign in first", signedImages: "Release images", unavailable: "Unavailable",
    rightsBefore: "Needed before the installation", rightsLater: "Installs, but an administrator has to help", rightsNow: "Works with your account",
    rightsRequest: "Request text for the administrator", rightsRequestCopy: "Copy the request",
    rightsSub: "Create Azure resources", rightsSubNo: "Create Azure resources: this account may not. Contributor on the subscription or on an existing resource group is needed.",
    rightsRp: "Azure resource providers", rightsRpNo: names => `Register Azure resource providers: ${names}`,
    rightsRole: "Give the managed identities their roles", rightsRoleNo: "Roles for the managed identities: the installation pauses once and shows the command for an Azure administrator. The Console needs these roles to read its images and secrets. The other roles can follow after the installation.",
    rightsWide: "Watching outside this resource group: this account cannot give the read role there, so FDAI sees only its own resource group until an administrator adds the role.",
    rightsApp: "Register the app for the Console sign-in", rightsAppNo: "Console sign-in: everything is installed, but nobody can sign in until an Entra administrator has run one command. The last page of the installation shows it.",
    rightsAppUnknown: "Console sign-in: it could not be checked whether this account may register an app. If not, the installation still finishes and the last page shows the command for an Entra administrator.",
    askIntro: (who, sub) => `Request: rights for the installation of FDAI\nInstalling account: ${who}\nTarget subscription: ${sub}\n\nThe rights are needed only during the installation and can be removed afterwards.`,
    askSub: "Azure: Contributor on the target, so that the resources can be created.",
    askRole: "Azure: Role Based Access Control Administrator on the target, so that the installation can give the FDAI managed identities their narrow roles. If you do not want to give this role, run the command that the installation shows when it pauses.",
    askWide: "Azure: Role Based Access Control Administrator on the subscriptions or the management group that FDAI should watch. FDAI gets only read roles there.",
    askRp: "Azure: register these resource providers:",
    askApp: "Microsoft Entra ID: the Application Developer role for the installing person, so that the sign-in app of the Console can be registered. If you do not want to give this role, run the command that the last page of the installation shows (Cloud Application Administrator, Application Administrator or Global Administrator).",
    askAppMi: "Microsoft Entra ID: a person who may register apps (Application Developer or higher) runs one command that the installation shows. The managed identity needs no Entra role.",
    blockedTitle: "When a company policy blocks the sign-in",
    blockedLead: "FDAI does not go around a policy. These ways stay inside it. Choose one before the installation.", blockedNow: "The organization refused this sign-in, so trying again does not help. These ways stay inside the policy.",
    blockedMi: "Managed identity of this VM", blockedMiHelp: "Works on an Azure VM without a personal sign-in. An administrator gives the identity Azure roles on the target. It needs no Entra role. Ask first whether your organization permits this.", blockedMiUse: "Use the managed identity",
    blockedPc: "Another computer", blockedPcHelp: "Run the Lifecycle Hub on a computer where your organization permits the Azure CLI sign-in. For a private network, that computer has to reach the target network.",
    blockedAsk: "Exception from the administrator", blockedAskHelp: "The administrator sees in the Entra sign-in logs which policy refused the sign-in, and decides about an exception for the time of the installation.",
    blockedAskText: detail => `Request: permit the Azure CLI sign-in for the installation of FDAI\n\nThe sign-in with az login was refused.${detail ? `\nMessage: ${detail}` : ""}\nPlease check in the Microsoft Entra sign-in logs which policy refused it, and whether an exception is possible for the installing account, this computer and the time of the installation.\nApplication: Microsoft Azure CLI (04b07795-8ddb-461a-bbee-02f9e1bf7b46)`,
    permRequired: "Required Azure permissions", permConnected: "Azure account connected", permAutoConnected: "Connected with the Azure sign-in on this computer", permVerified: "✓ Account & required permissions verified",
    permSplitBadge: "Split-privilege mode (handoff supported)",
    permSummaryDefault: "Subscription provisioning (Contributor/Owner), UAMI RBAC delegation, and required Azure Resource Providers are checked before deployment.",
    showPermDetails: "Permission details", hidePermDetails: "Hide details",
    showRailSummary: "Show summary details", hideRailSummary: "Hide summary details",
    permSubTitle: "Subscription provisioning",
    permSubDesc: "Create/use target resource group, VNet, ACR, ACA/AKS, PostgreSQL, Storage, and Managed Identities (Subscription or RG-scoped Contributor/Owner)",
    permUamiTitle: "Managed Identity RBAC delegation",
    permUamiDesc: "Assign AcrPull, Reader, and optional observability/OpenAI roles (Owner or User Access Admin; 1-time CLI handoff supported for Contributor)",
    permEntraTitle: "For reference: Entra app for Console sign-in",
    permEntraDesc: "You can start without this permission. If your account cannot register the app, everything else is installed and the last page shows the command for an Entra administrator.",
    permRpTitle: "Azure Policy & Resource Providers",
    permRpDesc: "No blocking Deny assignments; target-matrix Azure Resource Providers registered (auto-register button or 1-time Subscription Admin CLI supported)",
    permStateReady: "Checked on preflight", permStateVerified: "✓ Verified", permStateHandoff: "1-time admin handoff", permStateMissing: "Missing permission",
    runtimePlatformLabel: "Deployment runtime platform", runtimePlatformAria: "Deployment runtime platform",
    readOnlyTargetAria: "Read-only deployment target",
    runtimeAksTitle: "AKS (Azure Kubernetes Service)", recommendedTag: "Recommended",
    runtimeAksDesc: "Isolated executor, NetworkPolicy, full observability topology, and production baseline",
    runtimeAcaTitle: "ACA (Azure Container Apps)", managedTag: "Kubernetes",
    runtimeAcaDesc: "Managed Container Apps runtime without Kubernetes cluster operations. Keyless ACA remains observation-only.",
    databasePlacement: "Database placement", databaseModeLabel: "Same-region PostgreSQL hosting", databaseModeAria: "Same-region PostgreSQL hosting",
    dbManagedTitle: "Managed PostgreSQL Flexible Server", dbManagedTag: "AKS default",
    dbManagedDesc: "Azure PostgreSQL Flexible Server co-located in the same region (SSL, automated backups, PITR).",
    dbSelfHostedTitle: "Self-hosted PostgreSQL 16 (pgvector)", selfHostedTag: "ACA default",
    dbSelfHostedDesc: "AKS StatefulSet with Managed Disk PVC or ACA internal TCP container when Managed PG SKUs are restricted.",
    dbPostgresFlex: "PostgreSQL Flexible Server (recommended)", dbPostgresAks: "In-cluster AKS PostgreSQL (non-production)",
    dbHelp: "Managed PostgreSQL Flexible Server with pgvector and per-service roles.",
    configSummaryTitle: "✓ Target & connection summary",
    showConfigForm: "Show settings", hideConfigForm: "Hide settings", backToDeploy: "← Deploy & Connect",
    
    nextDirectUpdate: "Update the version",
    readyNewInstall: "Install another environment",
    nextEnrollAgent: "Connect the AKS agent", nextInstallations: "View Installations",
    guidedSummaryToggle: "View fixed target defaults & limits",
    advancedDiagToggle: "Preflight checks, diagnostics & scope",
    setupStepsAria: "Setup steps", reviewTargetBlueprintAria: "Deployment target blueprint",
    toolchainAria: "Local CLI toolchain", logLevelFilterAria: "Log level filter", wizardNavAria: "Wizard step navigation", modalSafeCloseNote: "Closing this window never cancels an active Azure deployment.",
  };
  const ko = {
    skip: "설정으로 이동", backToHub: "← 설치 현황", local: "로컬 설치 설정", language: "언어", eyebrow: "설치",
    title: "FDAI 설치 마법사",
    intro: "Azure를 연결하고 ACA 또는 AKS를 선택한 다음, 검토된 시작 기본값으로 FDAI Console을 배포하세요.",
    standalone: "이 로컬 Hub는 FDAI Runtime이나 PostgreSQL 없이 시작됩니다.",
    stepConnect: "Azure 연결", stepTarget: "설치 대상 선택", stepReview: "계획 검토 및 실행", stepReady: "설치 완료",
    authModeLabel: "Azure 연결 방식 (배포 실행 신원)",
    authModeAria: "Azure 연결 방식",
    authModeUserTitle: "사용자 Entra ID 로그인",
    authModeUserTag: "권장 · PC / 대화형",
    authModeUserDesc: "브라우저 또는 SSH 디바이스 코드로 로그인합니다. 로그인한 계정에 초기 FDAI Console 관리자(Owner) 권한이 자동 부여됩니다. 콘솔 로그인용 앱도 이 계정의 권한으로 만듭니다.",
    authModeUamiTitle: "VM 관리 ID (UAMI)",
    authModeUamiTag: "Azure VM 전용",
    authModeUamiDesc: "대화형 az login이 정책으로 차단된 Azure VM 환경용입니다. VM 머신 ID로 리소스를 배포하며, 2단계에서 사람 Console 관리자를 지정합니다. Entra 역할은 줄 필요가 없습니다. 콘솔 로그인용 앱은 앱을 등록할 수 있는 사람이 한 번 만듭니다.",
    uamiGuidanceTitle: "UAMI와 사용자 Entra ID 구분 안내",
    uamiGuidanceBody: "VM 관리 ID(UAMI)는 Azure 리소스 배포용 머신 신원이며, 사람 Entra ID 로그인이 아닙니다. 2단계에서 초기 Console 관리자(Owner) 이메일 또는 Object ID를 입력하고, 권한 분리 환경이라면 사전 등록 Entra App ID 입력 또는 Entra 관리자 1회 CLI 핸드오프를 준비하세요.",
    loginUami: "VM 관리 ID(UAMI)로 연결",
    workingReadonlyNotice: "현재 FDAI 배포가 실시간으로 진행 중입니다. 이 단계는 읽기 전용으로 확인할 수 있습니다.",
    workingReturnProgress: "진행 화면으로 돌아가기 →",
    navInspectConfig: "설정 요약 보기 (읽기 전용)",
    navReturnProgress: "진행 화면으로 돌아가기",
    permStagesPassedHeading: "✓ 권한 · Entra 단계 완료됨",
    railEdition: "에디션",
    editionLabel: "Console 에디션",
    releaseVersionLabel: "설치 버전 (Release)",
    releaseVersionLatest: "최신 배포 버전 (자동)",
    releaseVersionHelp: "Release Hub의 최신 SemVer 버전이 자동 선택됩니다. 필요 시 다른 버전을 선택할 수 있습니다.",
    editionLite: "경량(Lite) · 관측·알림 (무료 · 무워터마크)",
    editionStandard: "표준 SRE (서명된 Entitlement 또는 트라이얼 워터마크)",
    editionEnterprise: "풀 엔터프라이즈 (전체 8도메인 · 서명 필요)",
    editionRoleSre: "역할 템플릿: SRE 에이전트",
    editionRoleChange: "역할 템플릿: 변경 관리",
    editionRoleSecurity: "역할 템플릿: 보안 감시",
    editionRoleFinops: "역할 템플릿: FinOps · 비용",
    editionLiteHint: "경량 에디션은 허용된 경량 패널 범위 내에서 트라이얼이나 워터마크 없이 무료로 동작합니다.",
    editionSignedHint: "비경량 에디션은 업스트림 Ed25519 서명이 필요하며, 미서명 시 우측 하단 트라이얼 워터마크가 표시됩니다. 30일 트라이얼은 첫 실행 때 리소스 그룹이 아직 없어야 시작되며, 미리 만든 리소스 그룹에는 적용되지 않습니다.",
    stencilFileLabel: "선택 Stencil 프로필 JSON (최대 256 KiB):",
    preflightTitle: "사전 점검(Preflight) 체크리스트", preflightRefresh: "다시 점검",
    diagnosticsTitle: "실시간 진단 로그 및 롤백 가드",
    logAll: "전체", logWarn: "경고", logError: "오류",
    copyDiagnostics: "마스킹 JSON 복사", copiedDiagnostics: "복사됨!",
    viewLogs: "로그 보기",
    supportLogTitle: "설치 진단 로그",
    supportLogMaskDefault: "자동 마스킹 적용됨",
    supportLogClose: "닫기",
    supportLogFormatAria: "로그 형식",
    supportLogFormatText: "요약 텍스트 (전달용)",
    supportLogFormatJson: "구조화 JSON",
    supportLogRefresh: "새로 고침",
    supportLogCopy: "마스킹 로그 복사",
    supportLogCopied: "복사됨!",
    supportLogCopyFailed: "복사 실패 — 본문을 직접 선택해 복사하세요",
    supportLogLoading: "마스킹된 설치 로그를 불러오는 중입니다...",
    installLogTitle: "저장된 최근 실행 로그", installLogReport: "보고서 받기", installLogFull: "전체 로그 받기",
    installLogNote: "이 파일에 시크릿은 없지만 실제 이름과 주소가 들어 있습니다. 환경 정보를 봐도 되는 사람에게만 전달하세요.",
    installLogMissing: "이 Hub에서 실행한 설치가 아직 없습니다.",
    supportLogUnavailable: "지금 진단 로그를 불러올 수 없습니다. 상태를 새로 고친 뒤 다시 시도해 주세요.",
    noDiagnosticLogs: "아직 기록된 로그가 없습니다.",
    groupTarget: "배포 대상", groupTargetHelp: "설치할 구독과 런타임, 데이터베이스를 고릅니다.",
    globalNamesChecking: "전역 고유 이름을 쓸 수 있는지 Azure에서 확인하는 중...",
    globalNamesFree: n => `전역 고유 이름 ${n}개를 모두 쓸 수 있습니다.`,
    globalNamesBlocked: "Azure에서 만들 수 없는 이름이 있습니다. 계획을 만들기 전에 바꾸세요.",
    globalNamesUnknown: "전역 고유 이름을 쓸 수 있는지 Azure에서 확인하지 못했습니다. 계획은 계속 만들 수 있습니다.",
    globalNamesEdit: "이름 바꾸기", globalNameInUse: "✕ 사용 불가", globalTag: "전역 고유", globalTagOk: "전역 고유 · 사용 가능", globalTagBlocked: "전역 고유 · 사용 불가",
    namesRestored: "지난번 계획에 쓴 이름과 지역을 채웠습니다.", namesForget: "기본값으로 되돌리기",
    namesSavedHint: "계획을 만들면 이름과 지역이 저장되고, Hub를 다시 설치해도 그대로 채워집니다.",
    groupNaming: "이름과 위치", groupNamingHelp: "리소스를 만들 지역과 이름 규칙입니다.",
    groupNetwork: "네트워크", groupNetworkHelp: "FDAI VNet, 콘솔에 접속할 수 있는 범위, 아웃바운드 경로입니다.",
    groupAccess: "에디션과 권한", groupAccessHelp: "콘솔 기능, 읽을 수 있는 범위, 첫 관리자를 정합니다.",
    groupDetails: "세부 설정", groupDetailsHelp: "기본값 그대로 설치할 수 있습니다. 필요한 항목만 펼쳐서 바꾸세요.",
    liveLogTitle: "실시간 로그", liveLogOn: "실시간", liveLogOff: "종료됨", liveLogFollow: "최신 로그로 이동 ↓",
    liveLogLast: ago => `마지막 기록 ${ago} 전`, 
    reviewTargetTime: "예상 시간",
    estAbout: n => n < 1 ? "1분 이내" : `약 ${n}분`, estAtLeast: n => `${n}분 이상`,
    estLeft: n => n < 1 ? "1분 이내 남음" : `약 ${n}분 남음`, estLeftAtLeast: n => `${n}분 이상 남음`,
    estOver: "예상보다 오래 걸리는 중", estNone: "이 구성은 아직 측정한 시간이 없습니다.",
    estBasis: "실제 설치 1회에서 잰 시간입니다. 네트워크와 Azure 상황에 따라 달라집니다.",
    estOpen: names => `아직 측정한 시간이 없는 단계: ${names}`,
    stageOf: (n, total) => `${total}단계 중 ${n}단계`, startedAt: time => `${time} 시작`,
    logSource: {
      finalize: "설치 로그",
      execute: "설치", stage: "설치", resume: "이어서 설치", abort: "중단", cancel: "중단", kill_orphan: "중단",
      prepare_network: "네트워크 테스트", network: "네트워크", login: "Azure 로그인", accounts: "Azure 계정", providers: "리소스 공급자",
      install: "설치 대상", checkpoint: "진행 기록", configure: "설정", plan: "계획", decision: "승인", inspect: "상태 확인", reset: "초기화", bind_hub_entra: "Entra 설정", browser: "이 화면",
    },
    supportLogMaskNote: "시크릿은 제거되고 고객 식별자(구독·테넌트 ID, 이메일, IP, 리소스명)는 세션별 가명(예: sub#a1b2)으로 자동 치환됩니다. 내용을 직접 확인한 뒤 안심하고 복사해 전달할 수 있습니다.",
    rollbackGuide: "롤백 체크리스트", 
    rollbackPlanTitle: "무파괴 롤백 · 점검 체크리스트", 
    failureErrorDetailTitle: "Azure 오류 원문",
    handoffPhase: "관리자 작업 대기",
    verifyHandoff: "확인하고 이어서 설치", verifyingHandoff: "확인 중...",
    
    consoleEntraAppIdLabel: "사전 등록된 Entra App ID (선택 · 권한 분리 고객사용)",
    consoleEntraAppIdHelp: "비워 두면 Entra Easy Auth 앱을 자동으로 생성/재사용합니다. 고객사 Entra 관리자가 미리 앱을 등록하고 소유자로 지정해 준 경우 Application (client) ID를 입력하면 Entra 핸드오프 없이 진행됩니다.",
    invalidConsoleEntraAppId: "유효한 UUID 형식의 Entra Application (client) ID를 입력하세요.",
    consoleOwnerIdLabel: "초기 Console 관리자(Owner)",
    consoleOwnerIdHelp: "로그인한 계정이 자동으로 지정됩니다. 다른 사람을 지정하려면 이메일 또는 Entra Object ID로 바꾸세요. 비워 두면 로그인한 계정이 관리자가 됩니다.",
    consoleOwnerIdHelpMi: "VM 관리 ID로 로그인되어 있습니다. 관리자로 지정할 사람의 이메일 또는 Entra Object ID를 입력하세요. 비워 두면 배포 후 직접 권한을 부여해야 합니다.",
    consoleOwnerChecking: "계정을 확인하는 중입니다...",
    consoleOwnerFound: "확인됨: {name}",
    consoleOwnerNotFound: "이 테넌트에서 계정을 찾을 수 없습니다. 이메일을 확인하거나 Entra Object ID를 입력하세요.",
    consoleOwnerAmbiguous: "이 이메일을 쓰는 계정이 둘 이상입니다. Entra Object ID를 입력하세요.",
    consoleOwnerUnknown: "현재 계정으로는 이 사용자를 조회할 수 없습니다. 배포할 때 다시 확인합니다.",
    invalidConsoleOwnerId: "유효한 Entra 사용자 Object ID(UUID) 또는 이메일(예: admin@contoso.com)을 입력하세요.",
    consoleOwnerHandoffTitle: "관리자가 될 계정에 Owner 역할 부여",
    consoleOwnerHandoffDesc: "VM의 관리 ID로 설치해서 아직 관리자가 없습니다. Entra 관리자가 이 명령을 한 번 실행합니다.",
    consoleOwnerPlaceholderHint: "<USER_OBJECT_ID>는 관리자가 될 사람의 개체 ID로 바꾸세요.",
    consoleSignInSetupTitle: "콘솔 로그인 설정 마치기",
    consoleSignInMissingDesc: "다른 설치는 모두 끝났습니다. 설치한 계정에 로그인용 앱을 등록할 권한이 없어, 아직 아무도 콘솔에 로그인할 수 없습니다. Microsoft Entra ID에서 앱을 등록할 수 있는 사람(Cloud Application Administrator, Application Administrator, Global Administrator 중 하나)에게 이 명령을 전달하세요. 관리 ID에는 이런 역할이 필요 없습니다. 명령을 실행한 뒤 여기에서 로그인 설정을 적용하세요. 이 화면은 상태를 보관하므로 나중에 다시 와도 됩니다.",
    consoleSignInApply: "로그인 설정 적용",
    consoleSignInSetupDesc: "FDAI를 설치한 관리 ID는 Entra 앱을 확인하거나 바꿀 수 없습니다. Entra 관리자가 아래 명령을 한 번 실행해야 콘솔에 로그인할 수 있습니다. 이 명령은 로그인 주소, 앱 역할, 첫 Owner를 설정합니다. 이 설치본에서 이미 실행했다면 더 할 일이 없습니다.",
    consoleSecretExpiry: "콘솔 로그인용 클라이언트 시크릿은 만든 날부터 1년 뒤 만료되고, 만료되면 아무도 로그인할 수 없습니다. 그 전에 새로 만드세요. 방법은 설치 안내의 \"콘솔 로그인용 클라이언트 시크릿 새로 만들기\"에 있습니다.",
    consolePendingAccessTitle: "빠진 권한 주기",
    consolePendingAccessHelp: "설치한 계정이 역할을 줄 수 없어, FDAI가 아래 권한 없이 동작하고 있습니다. 권한을 주기 전에는 해당 범위의 리소스, 비용, 경고, 로그가 콘솔에 나오지 않습니다. 역할을 줄 수 있는 관리자에게 이 명령을 전달하세요. 다시 설치할 필요는 없습니다.",
    consoleDnsLinkHelp: "설치 프로그램이 이 영역을 허브 VNet에 연결하지 못해, 허브를 거치는 사내망에서는 아직 주소가 열리지 않습니다. 허브 VNet 관리자가 아래 명령을 한 번 실행하세요.",
    
    failureHandoffTitle: "권한이 있는 계정으로 이 명령을 실행하세요", copyFailureHandoff: "권한 계정용 CLI 명령 복사",
    abortCancelBtn: "취소",
    status: "설치 상태", refresh: "상태 새로 고침", connecting: "연결 중",
    initializing: "인증된 로컬 설정 세션을 여는 중입니다...", request: "요청", action: "작업",
    errorCode: "오류 코드", account: "Azure 연결", accountConnectedBadge: "연결됨", switchAccount: "다른 계정으로 로그인",
    loginHelp: "이 컴퓨터에서 Microsoft 로그인 창이 열립니다. 배포할 구독은 2단계에서 선택할 수 있습니다.",
    loginHelpOneClick: "이미 로그인된 계정은 브라우저 없이 한 번의 클릭으로 연결됩니다. 배포할 구독은 2단계에서 선택할 수 있습니다.",
    optionalFieldsTitle: "선택 항목", optionalFieldsHelp: "태그, 릴리스 버전, Entra 앱을 바꿀 때만 여세요. 모두 기본값이 있어 닫아 두어도 설치할 수 있습니다.",
    optionalFieldsDefault: "기본값 사용", optionalFieldsCheck: "확인 필요",
    workstationAccounts: "이 컴퓨터에 이미 로그인된 계정", oneClickLogin: "원클릭 연결",
    autoConnecting: "이 컴퓨터의 Azure 로그인을 확인하는 중입니다...",
    loginHelpConnected: "현재 Azure CLI 계정이 연결되었습니다. 아래 2단계에서 대상 구독과 런타임을 선택해 배포하거나, 필요 시 다른 계정으로 전환하세요.",
    signInOptions: "로그인 옵션", tenant: "Azure 테넌트 ID 또는 도메인 (선택 사항)",
    tenantHelp: "비워 두면 현재 활성화된 Azure CLI 테넌트를 사용하며, 다른 테넌트로 로그인하려면 테넌트 ID 또는 도메인을 입력하세요.",
    deviceCode: "브라우저 없는 터미널/SSH 환경: 디바이스 코드로 로그인 (https://microsoft.com/devicelogin)",
    managedIdentity: "VM Managed Identity로 로그인 (정책으로 대화형 az login이 차단된 VM 환경)",
    managedIdentityId: "User-Assigned Managed Identity Client ID 또는 Resource ID (선택)",
    managedIdentityIdHelp: "VM에 단일 Managed Identity만 있으면 비워 두세요. User-Assigned Managed Identity가 여러 개라면 Client ID(UUID) 또는 ARM Resource ID를 입력하세요.",
    invalidManagedIdentityId: "유효한 Managed Identity Client ID(UUID) 또는 ARM Resource ID(/subscriptions/.../userAssignedIdentities/...)를 입력하세요.",
    invalidTenant: "유효한 Azure 테넌트 ID 또는 도메인을 입력하세요.",
    orderedLifecycle: "순서가 지정된 수명 주기", stagesTitle: "구성 단계",
    login: "Azure 로그인", accounts: "현재 구독 새로 고침", configure: "배포 대상 선택",
    installTargetLabel: "배포할 구성 요소", installTargetAria: "배포 대상",
    targetConsoleTitle: "FDAI 관리 콘솔 (Console)", targetConsoleDesc: "3-서비스 FDAI Console 스택(ACA 또는 AKS)과 동일 리전 PostgreSQL을 배포합니다.",
    targetHubTitle: "상시 Lifecycle Hub (ACA)", targetHubTag: "24시간 상시 Hub", targetHubDesc: "fdai-hub를 Azure Container Apps 상시 서비스로 배포합니다. Contributor + Entra 담당자 2단계 핸드오프를 지원합니다.",
    hubOptionsSummary: "상시 Hub 세부 설정 및 선택 Entra 운영자 인증 (2단계)",
    hubEntraDeferHint: "Azure Contributor 계정에 Entra 앱 등록 권한이 없다면 Entra 항목을 비워 두세요. 1단계는 안전 잠금(fail-closed) 상태로 먼저 배포되며, 4단계에서 Entra 담당자용 Redirect URI와 CLI 명령을 바로 생성해 드립니다.",
    hubAppNameLabel: "Container App 이름 (선택)", hubImageLabel: "Hub 컨테이너 이미지 (비우면 최신 공개 이미지)",
    hubEntraTenantLabel: "Entra 테넌트 ID (선택)", hubEntraClientLabel: "Entra 앱 Client ID (선택)",
    hubEntraOperatorIdsLabel: "운영자 Entra Object ID (선택, 쉼표 구분)",
    hubHandoffTitle: "2단계: Entra 운영자 인증 핸드오프", hubHandoffPending: "Entra 연결 대기", hubHandoffBound: "Entra 인증 활성",
    hubHandoffDesc: "상시 Lifecycle Hub가 안전 잠금(fail-closed) 대기 상태로 정상 가동되었습니다. 아래 Redirect URI 또는 CLI 명령을 Entra 담당자에게 전달한 뒤, 발급된 Client ID를 입력해 운영자 로그인을 활성화하세요.",
    hubHandoffDescBound: "상시 Lifecycle Hub에 Entra 운영자 인증이 연결되어 정상 활성화되었습니다.",
    hubHandoffRedirectLabel: "SPA Redirect URI", hubHandoffScopeLabel: "필수 Scope",
    copyHubRedirectUri: "Redirect URI 복사", copyHubEntraAdminCli: "Entra 담당자 CLI 복사",
    hubBindEntraBtn: "Entra 운영자 인증 연결",
    openLifecycleHub: "상시 Lifecycle Hub 열기", copyLifecycleHubUrl: "Hub URL 복사",
    targetSubscriptionHelp: "FDAI를 이 구독에 설치합니다. 구독을 바꾸면 대기 중인 계획과 점검 결과가 지워집니다.",
    targetSubscriptionDefault: "az login에서 선택된 구독을 기본으로 골라 두었습니다. 다른 구독을 고르면 그곳에 설치하며, 대기 중인 계획과 점검 결과는 지워집니다.",
    targetSubscriptionCli: "az login 기본 구독",
    targetSubscriptionSingle: "이 테넌트에서 이 계정이 쓸 수 있는 구독은 이것뿐입니다. 다른 구독을 쓰려면 권한을 받은 뒤 다시 로그인하세요.",
    targetSubscriptionLocked: "저장된 계획은 기존 구독을 유지합니다. 다른 구독을 선택하려면 설정을 초기화하세요.",
    region: "Azure 지역", regionHelp: "대상에서 지원하는 Azure 위치 이름을 영문 소문자와 숫자로 입력하세요.",
    regionSelectHelp: "컴퓨트, VNet, ACR, PostgreSQL이 함께 배포되는 Azure 리전입니다. 구독에 SKU 또는 네트워크 쿼터가 부족하면 다른 리전을 선택하세요.",
    cost: "월 비용 상한 (USD)", costHelp: "계획 수립용 한도입니다. 청구 한도나 예상 비용이 아닙니다.",
    workload: "워크로드 토큰 (선택 사항)",
    workloadHelp: "비워 두면 충돌하지 않는 이름(fdai, fdaiboot 등)을 자동으로 선택합니다.",
    approvalMode: "체크포인트 승인 모드",
    approvalContinuous: "비파괴 단계 자동 연속 실행",
    approvalStepwise: "모든 단계마다 수동 검토 및 승인",
    approvalModeHelp: "리소스 삭제·교체가 포함된 계획은 항상 별도 확인을 위해 일시 중지됩니다.",
    invalidWorkload: "영문 소문자와 숫자로 된 2~12자 워크로드 이름을 입력하세요.",
    artifacts: "설치 아티팩트", hubMode: "서명된 사전 빌드 이미지",
    hubHelp: "기본 방식입니다. 별도로 신뢰를 확인한 공개 키로 Release Hub 아티팩트를 검증합니다. 실패해도 소스 빌드로 자동 전환하지 않습니다.",
    sourceMode: "정리된 소스 체크아웃에서 빌드",
    sourceHelp: "Release Hub 이미지에 의존하지 않는 소스 설치를 명시적으로 선택합니다.",
    publicKey: "신뢰할 수 있는 Release Hub 공개 키 (Ed25519 PEM)",
    keyWarning: "독립적으로 신뢰할 수 있는 경로에서 공개 키를 확인하세요. 개인 키, 자격 증명, 비밀 값은 붙여 넣거나 업로드하지 마세요.",
    keyFile: "또는 공개 PEM 파일 읽기 (최대 4 KiB)", sourceRoot: "이 Hub 호스트의 정리된 체크아웃 경로",
    sourcePathHelp: "로컬 절대 경로를 입력하세요. 백엔드는 계획을 준비하기 전에 커밋된 소스를 검증합니다.",
    baselineTitle: "기존 AKS 리소스 구성",
    baseline: "read-only-console 런타임 프로파일도 기존 AKS 인프라와 지원 리소스를 배포합니다. 비용을 줄인 런타임이 아닙니다. 각 계획에서 실제 리소스와 비용 근거를 검토하세요.",
    prepareHelp: "기본값은 런처에서 안전하게 고정되며, 아래 대상 구독·런타임·DB·설치 리소스 그룹을 확인한 뒤 다음 단계에서 실제 배포 계획을 검토합니다.",
    prepare: "다음: 계획 검토 →", preparePlanning: "Azure에서 확인하는 중...", hubImageNewest: "서명된 최신 Hub 이미지", decision: "승인 검토",
    reviewPreapplyNote: "아직 Azure 리소스가 생성되거나 변경되지 않았습니다. 아래 계획을 승인해야 배포가 시작됩니다.",
    reviewTargetSubscription: "Azure 구독", reviewTargetRg: "설치 리소스 그룹", reviewTargetRegion: "대상 리전",
    reviewTargetRuntime: "런타임 · 데이터베이스", reviewTargetEdition: "에디션 · 아티팩트", reviewTargetResources: "생성 · 구성될 Azure 리소스",
    reviewTargetNetwork: "네트워크 격리 (Private Endpoint)",
    networkAccessLabel: "네트워크 격리 및 Private Endpoint",
    networkAccessAria: "네트워크 격리 모드",
    netModePublicTitle: "공개 (Public)",
    netModePublicDesc: "가장 간단한 구성입니다. ACA 자체 호스팅 NFS 스토리지에만 Private Endpoint를 생성합니다.",
    netModePrivateBackendsTitle: "백엔드 Private Endpoint (권장)",
    netModePrivateBackendsDesc: "ACR·PostgreSQL·스토리지를 Private Endpoint로 연결하고 콘솔은 내부 전용으로 배포합니다. AKS API 서버는 공개로 유지됩니다.",
    netModeFullPrivateTitle: "완전 폐쇄망 (Full Private)",
    netModeFullPrivateDesc: "백엔드 Private Endpoint 구성에 더해 AKS API 서버도 비공개로 만듭니다. VPN·Bastion·VNet 피어링 접속이 필요합니다.",
    privateNetBackendsNotice: "ACR Premium과 Private Endpoint를 사용하고 DB 마이그레이션은 VNet 안에서 실행합니다. 콘솔에는 공인 주소가 없으므로 프라이빗 DNS 영역을 조회할 수 있는 사내망(VPN, ExpressRoute, 피어링된 VNet)에서 접속해야 합니다.",
    privateNetFullNotice: "완전 폐쇄망 모드는 콘솔까지 VNet 내부 전용으로 배포합니다. 배포 후에는 프라이빗 DNS 영역을 조회할 수 있는 사내망(VPN, ExpressRoute, 피어링된 VNet)에서 접속해야 합니다.",
    privateDnsModeLabel: "Private DNS 영역 정책",
    privateDnsAuto: "대상 리소스 그룹에 자동 생성",
    privateDnsExisting: "기존 중앙 Private DNS 리소스 그룹 재사용",
    privateDnsRgLabel: "기존 Private DNS 리소스 그룹",
    aiModelLabel: "채팅에 쓸 AI 모델",
    aiModelAuto: "기존 모델 사용, 없으면 새로 만들기 (기본값)",
    aiModelExisting: "기존 모델만 사용",
    aiModelHelp: "구독에 채팅 모델이 있는 Azure OpenAI 계정이 없으면 설치할 때 계정과 모델을 함께 만듭니다. 비용은 사용한 토큰만큼 나오고, 비공개 방식에서는 Private Endpoint 비용이 더해집니다. 요청은 설치 리전 밖의 Azure에서 처리될 수 있습니다. 모델을 만들지 못해도 설치는 AI 채팅 없이 계속됩니다.",
    observeScopeLabel: "읽기 권한을 부여할 범위",
    observeScopeMg: "관리 그룹 (기본값: 루트)",
    observeScopeSelected: "구독과 리소스 그룹을 목록에서 선택",
    observeFilterLabel: "구독 또는 리소스 그룹 찾기",
    observeListLabel: "구독과 리소스 그룹",
    observeCount: "선택: 구독 전체 {subs}개, 리소스 그룹 {groups}개",
    observeShowGroups: "리소스 그룹 ({count})",
    observeWholeSub: "구독 전체 (나중에 만든 리소스 그룹도 포함)",
    observeInstallSub: "설치 구독",
    observeInSub: "구독 전체에 포함됨",
    observeOwnGroup: "이 설치의 FDAI 리소스 그룹",
    observeMissing: "찾을 수 없습니다. 이름이 잘못되었으면 선택을 해제하세요.",
    observeNoGroups: "현재 계정으로 볼 수 있는 리소스 그룹이 이 구독에 없습니다.",
    observeNoMatch: "검색 결과가 없습니다.",
    observeSearchBusy: "구독의 리소스 그룹을 읽는 중입니다. Azure를 읽기만 하고 변경하지 않습니다.",
    observeSearchDenied: "현재 계정에 리소스 그룹을 조회할 권한이 없습니다. 구독 전체는 선택할 수 있습니다.",
    observeSearchFailed: "리소스 그룹을 읽지 못했습니다. 다시 검색하거나 구독 전체를 선택하세요.",
    observeSearchPartial: "Azure가 목록의 일부만 반환했습니다. 원하는 그룹이 없으면 구독 전체를 선택하세요.",
    observeSelectedHelp: "구독을 펼치면 리소스 그룹을 하나씩 선택할 수 있습니다.",
    observeInstalledSame: "FDAI가 이미 설치되어 있습니다. 지금 사용 중인 범위입니다.",
    observeInstalledOther: "FDAI가 이미 다른 범위로 설치되어 있습니다: {scope}. 범위를 좁혀도 이미 부여된 역할은 그대로 남습니다. 필요 없는 역할은 관리자가 제거해야 합니다.",
    observeInstalledUnknown: "FDAI가 이미 설치되어 있는지 확인하지 못했습니다. 설치되어 있다면 선택한 범위가 원하는 것보다 넓지 않은지 확인하세요.",
    observeWhole: "구독 전체",
    observeScopeSub: "설치 구독만",
    observeScopeRg: "리소스 그룹 이름 직접 입력",
    observeScopeHelp: "FDAI가 읽을 수 있는 최대 범위입니다. 실제로 관측할 대상은 설치 후 콘솔 설정 > 관제 범위에서 고릅니다. 읽기 역할만 부여하며 리소스를 변경할 권한은 부여하지 않습니다. 계정에 역할을 부여할 권한이 없어도 설치는 계속되고, 관리자가 실행할 명령이 출력됩니다.",
    observeMgLabel: "관리 그룹 ID (선택)",
    observeMgHelp: "비워 두면 테넌트의 모든 구독을 포함하는 루트 관리 그룹을 사용합니다.",
    readerGroupLabel: "읽기 전용 관리 ID(최대 20개)에 역할을 주는 방법",
    readerGroupDefault: "관리 ID마다 하나씩 할당 (기본)",
    readerGroupCreate: "새 Entra 그룹을 만들어 한 번만 할당",
    readerGroupExisting: "이미 있는 Entra 그룹 사용",
    readerGroupIdLabel: "그룹의 개체 ID",
    readerGroupHelp: "그룹을 쓰려면 Entra 그룹을 만들거나 구성원을 추가할 권한이 필요합니다. 그룹을 만들 권한이 없으면 관리 ID마다 하나씩 할당하고 설치를 계속합니다. Azure가 그룹을 적용하기까지 몇 시간이 걸릴 수 있으며, 그동안에도 기본 수집은 동작합니다. 이 용도로만 쓰는 그룹을 사용하세요.",
    observeRgsLabel: "리소스 그룹 (선택)",
    observeRgsHelp: "설치 구독에 있는 이름을 쉼표로 구분해 입력하세요. 비워 두면 FDAI 리소스 그룹만 사용합니다.",
    reviewTargetObserve: "읽기 권한 범위",
    reviewTargetAi: "채팅에 쓸 AI 모델",
    observeReviewNote: "읽기 역할만",
    observeRootMg: "루트 관리 그룹",
    observeMgNamed: "관리 그룹",
    observeSub: "설치 구독",
    observeRgOwn: "FDAI 리소스 그룹",
    observeRgNamed: "리소스 그룹",
    egressModeLabel: "아웃바운드 경로",
    egressChoose: "아웃바운드 경로 선택",
    egressUdr: "허브 경유(UDR), 공인 IP 없음",
    egressNat: "NAT 게이트웨이, 아웃바운드 공인 IP 1개",
    egressExisting: "기존 설치 구성을 그대로 유지",
    egressHelpNone: "사설 네트워크에는 기본 아웃바운드 경로가 없습니다. Azure와 Release Hub에 연결할 방법을 선택하세요.",
    egressHelpUdr: "모든 아웃바운드 트래픽이 허브를 거칩니다. 공인 IP를 만들지 않습니다.",
    egressHelpNat: "아웃바운드 전용 공인 IP 1개와 NAT 게이트웨이를 만듭니다. 이 IP로는 외부에서 접속할 수 없습니다.",
    egressHelpExisting: "이미 실행 중인 설치를 업데이트할 때만 사용합니다. 새 설치에는 사용할 수 없습니다.",
    egressNextHopLabel: "허브 로드 밸런서 또는 방화벽 IP",
    egressNextHopHelp: "아웃바운드 트래픽을 전달하는 내부 로드 밸런서(ILB) 또는 방화벽의 사설 IPv4 주소입니다.",
    hubVnetLabel: "허브 VNet",
    hubVnetLabelOptional: "허브 VNet (선택)",
    nextHopLabel: "다음 홉",
    hubSearchAgain: "다시 검색",
    hubEnterManually: "직접 입력",
    hubNone: "허브 없음",
    hubChoose: "허브 VNet 선택",
    hubSearching: "검색 중...",
    hubGateway: "게이트웨이 서브넷 있음",
    hubNoNextHop: "다음 홉 없음",
    hubNotFound: "검색 결과에 없음",
    nextHopChoose: "다음 홉 선택",
    nextHopChooseHub: "허브 VNet을 먼저 선택하세요",
    nextHopFirewall: "Azure Firewall",
    nextHopLoadBalancer: "내부 로드 밸런서",
    nextHopNoneFound: "이 VNet에서 다음 홉을 찾지 못했습니다. Azure Firewall 또는 HA 포트 규칙이 있는 Standard 내부 로드 밸런서여야 합니다. IP 주소를 알고 있으면 직접 입력하세요.",
    hubSearchBusy: "계정의 구독에서 허브 VNet을 검색하고 있습니다. Azure를 조회만 하며 아무것도 바꾸지 않습니다.",
    hubSearchReady: "찾은 VNet: {count}개, 다음 홉이 있는 VNet: {usable}개",
    hubSearchPartial: "Azure가 결과의 일부만 반환했습니다. 허브가 목록에 없으면 직접 입력을 선택하세요.",
    hubSearchEmpty: "계정으로 조회할 수 있는 VNet이 없습니다. 다시 검색하거나 값을 직접 입력하세요.",
    hubSearchSignIn: "Azure에 다시 로그인해야 합니다. 1단계에서 다시 로그인하거나 값을 직접 입력하세요.",
    hubSearchDenied: "계정에 이 구독을 조회할 권한이 없습니다. Reader 역할을 요청하거나 값을 직접 입력하세요.",
    hubSearchFailed: "검색을 마치지 못했습니다. 다시 검색하거나 값을 직접 입력하세요.",
    hubVnetIdLabel: "허브 VNet 리소스 ID",
    hubVnetIdLabelOptional: "허브 VNet 리소스 ID (선택)",
    hubVnetIdHelp: "허브는 다른 구독에 있어도 됩니다. 권한이 있으면 양쪽 피어링을 자동으로 만들고, 없으면 허브 관리자가 실행할 명령을 보여 줍니다.",
    egressRequired: "사설 네트워크의 아웃바운드 경로를 선택하세요.",
    egressHubVnetRequired: "허브 VNet을 선택하거나 리소스 ID를 입력하세요.",
    invalidHubVnetId: "전체 VNet 리소스 ID를 입력하세요: /subscriptions/<id>/resourceGroups/<이름>/providers/Microsoft.Network/virtualNetworks/<이름>",
    egressNextHopRequired: "다음 홉을 선택하거나 허브 로드 밸런서 또는 방화벽의 사설 IP 주소를 입력하세요.",
    peeringPickerLabel: "피어링",
    appSubnetLabel: "애플리케이션 서브넷",
    endpointSubnetLabel: "Private Endpoint 서브넷",
    subnetNew: "새 서브넷 만들기",
    subnetPickerHelp: "FDAI용으로 준비한 서브넷이 있으면 선택하세요. 그 서브넷의 라우팅 테이블은 그대로 둡니다. 새 서브넷은 VNet의 빈 대역에 만듭니다.",
    subnetUsed: "사용 중",
    subnetTaken: "다른 용도로 선택됨",
    subnetOtherService: "다른 서비스가 사용 중",
    subnetReserved: "Azure 예약",
    subnetSmall: "너무 작음, /{size} 필요",
    peeringNew: "새 피어링 만들기",
    peeringConnected: "연결됨",
    peeringNotConnected: "연결 안 됨",
    peeringNone: "대상 구독과 선택한 리전에 이 허브와 피어링된 VNet이 없습니다.",
    peeringChoose: "피어링을 이미 만들었으면 선택하세요. 그 피어링의 VNet과 리소스 그룹에 FDAI를 설치합니다.",
    peeringSelected: "이 피어링을 사용해 리소스 그룹 {group}의 VNet {vnet}에 FDAI를 설치합니다.",
    peeringIncomplete: "이 피어링은 한쪽이 없거나 연결되지 않았습니다. Azure에서 가능하면 네트워크 테스트가 빠진 쪽을 만듭니다.",
    fdaiPeeringNameLabel: "FDAI 쪽 피어링 이름",
    hubPeeringNameLabel: "허브 쪽 피어링 이름",
    peeringNameHelp: "두 이름은 VNet 이름으로 자동으로 채워집니다. 조직의 명명 규칙이 다르면 바꾸세요. 피어링은 만든 뒤에 이름을 바꿀 수 없습니다.",
    peeringNameFixed: "이미 만들어진 피어링의 이름입니다. Azure에서는 이름을 바꿀 수 없습니다.",
    invalidPeeringName: "피어링 이름은 영문자, 숫자, _, ., -로 80자까지 입력하세요. 영문자나 숫자로 시작하고 영문자, 숫자, _로 끝나야 합니다.",
    reviewPeeringNames: "피어링 이름",
    invalidEgressNextHop: "접두사 길이 없이 사설 IPv4 주소 하나를 입력하세요 (10.x, 172.16-31.x, 192.168.x).",
    checkNetwork: "허브 연결 확인",
    checkNetworkBusy: "확인 중...", checkNetworkAgain: "다시 확인",
    checkNetworkNow: (seconds, done) => `허브와 Azure를 조회하는 중 · ${seconds}초${done ? ` · ${done}개 확인됨` : ""}`,
    checkNetworkCommands: n => `Hub가 실행한 명령 ${n}개 (조회 전용)`,
    checkNetworkHelp: "허브, 피어링, 주소 대역, 다음 홉을 조회만 합니다. 리소스를 만들지 않습니다. 실제 통신 채널은 3단계에서 테스트합니다.",
    checkFail: "실패", checkWarn: "주의", checkUnverified: "미검증", checkPass: "통과",
    planReady: "설치 계획이 준비되었습니다", planExpired: "설치 계획이 만료되었습니다",
    planTimeLeft: n => n < 1 ? "계획 유효 시간 1분 미만" : `계획 유효 시간 ${n}분 남음`, planExpiredAt: at => at ? `${at}에 만료됨` : "",
    planExpiredLead: "계획을 다시 만들면 바로 이어서 할 수 있습니다.",
    planExpiredKeep: "입력값은 그대로 유지됩니다.", planExpiredKeepTest: "입력값과 네트워크 테스트 결과는 그대로 유지됩니다.",
    replan: "같은 값으로 계획 다시 만들기",
    runHead: { working: "설치하고 있습니다", workingDry: "드라이런을 실행하고 있습니다", failed: n => `설치가 ${n}단계에서 멈췄습니다`, failedDry: n => `드라이런이 ${n}단계에서 멈췄습니다`, failedPlain: "작업을 끝내지 못했습니다", unverified: "설치 결과를 확인하지 못했습니다", handoff: "관리자 작업이 한 번 필요합니다", stopped: "설치를 중단했습니다", stoppedDry: "드라이런을 중단했습니다", orphan: "이전에 시작한 설치가 아직 실행 중입니다", done: "설치가 끝났습니다" },
    runKeeps: "이 창을 닫아도 계속됩니다. Hub 프로그램은 켜 두세요.", runKeepsDry: "드라이런은 Azure를 바꾸지 않습니다.",
    runDone: (n, total) => `${total}단계 중 ${n}단계 완료`, runNoChange: "Azure 변경 없음", runNow: "지금:", runElapsed: time => `${time} 지남`,
    runUpdated: sec => sec <= 1 ? "방금 갱신" : `${sec}초 전 갱신`,
    runStop: "설치 중단", runStopDry: "드라이런 중단", runKeep: "계속 설치", runKeepDry: "계속 실행",
    runStopAsk: "설치를 중단할까요?", runStopAskDry: "드라이런을 중단할까요?",
    runStopText: n => `지금까지 만든 Azure 리소스는 남고 비용도 계속 발생합니다. ${n ? `나중에 ${n}단계부터 이어서 할 수 있습니다.` : "나중에 이어서 할 수 있습니다."}`, runStopTextDry: "드라이런은 Azure에 아무것도 만들지 않았습니다.",
    runWord: { failed: "멈춤", handoff: "관리자 대기", stopped: "중단함" },
    failPlain: "설치를 끝내지 못했습니다", failUnverified: "마지막 확인을 끝내지 못했습니다",
    runSkips: n => `완료된 ${n}단계는 확인만 하고 건너뜁니다.`,
    runRestored: "Hub를 다시 시작한 뒤에도 진행 상태가 그대로 남아 있습니다.",
    runUpgraded: (from, to) => `이전 Hub 버전(${from})이 저장한 진행 상태를 현재 버전(${to})에서 이어 갑니다.`,
    resumeFrom: n => `${n}단계부터 다시 시작`, resumeStopped: "이어서 설치", resumeDry: "드라이런 다시 시작", resumeUnchecked: "확인 없이 이어서 설치",
    stoppedTitle: n => n ? `${n}단계부터 이어서 할 수 있습니다` : "이어서 설치할 수 있습니다", stoppedTitleDry: "드라이런을 다시 시작할 수 있습니다",
    stoppedCost: "지금까지 만든 Azure 리소스는 남아 있고 비용이 발생합니다.", stoppedWait: sec => `방금 중단했다면 약 ${Math.max(1, Math.round(sec / 60))}분 뒤에 이어서 설치하세요.`,
    handoffWaits: n => n ? `설치는 ${n}단계에서 기다리고 있습니다.` : "설치가 기다리고 있습니다.", handoffKeeps: n => `완료된 ${n}단계는 그대로 유지됩니다.`,
    handoffStepCommand: "관리자에게 이 명령을 전달하세요", handoffRole: role => `필요한 역할: ${role}`, moreGuidance: "자세한 안내",
    copyCommand: "명령 복사", recoveryNote: "저장된 상태 점검, 설정 초기화", refCreated: "만든 리소스",
    readyFinished: (at, took) => [at && `${at} 완료`, took && `${took} 걸림`].filter(Boolean).join(" · "),
    readyStart: "Console을 열어 시작하세요", readyStartHub: "상시 Lifecycle Hub가 준비되었습니다", readyTasks: n => n === 1 ? "할 일이 한 가지 남았습니다" : `${["", "", "두", "세", "네"][n] || n} 가지만 하면 시작할 수 있습니다`,
    readyOpenTitle: "Console 열기", readyOpenPrivate: "사설망 설치라서 사내망이나 VPN에 연결된 상태에서만 열립니다.", readyOpenPublic: "회사 계정으로 로그인하세요.",
    accessAgain: "다시 확인", accessCopyRequest: "네트워크 담당자 요청문 복사",
    readyOpenAllowed: list => `허용한 주소(${list})에서만 열립니다. 다른 주소에서는 403 오류가 나옵니다.`,
    readyRecord: "설치 기록", readyRecordNote: n => `${n}단계 완료 · 단계별 시간과 로그`, consoleDnsLinkTitle: "사설 주소를 허브 네트워크에 연결",
    wlUsed: "이 설치에 사용한 계획",
    sumPlace: "설치 위치", sumNetwork: "네트워크", sumVersion: "버전", sumSubscription: "구독",
    sumRange: { none: "주소 대역 자동 선택", udr: "허브 경유, 공인 IP 없음", nat: "NAT 게이트웨이", existing: "기존 네트워크", public: "공개 접속" },
    checksHeading: "배포 전 확인", checksSkipAll: "건너뛰고 바로 배포할 수 있습니다", checksSkipDry: "드라이런은 건너뛰어도 됩니다",
    tagRecommended: "권장", tagOptional: "선택",
    prereqHeading: "사전 준비", prereqMore: "항목 보기",
    prereqFix: n => `고쳐야 할 항목 ${n}건`, prereqReview: n => `관리자가 확인할 항목 ${n}건`,
    prereqFixHelp: "2단계에서 값을 고치지 않으면 설치가 멈춥니다.",
    prereqReviewHelp: "관리자가 항목마다 한 번만 처리하면 됩니다. 명령이 보이는 항목은 지금 미리 실행할 수 있습니다. 명령이 없는 항목은 배포가 그 단계에서 멈추고 명령을 보여 줍니다.",
    networkTestRunning: (at, all) => `테스트 중 · ${all}단계 중 ${at}단계`,
    networkTestPassed: (ok, other) => other ? `통과 · ${ok}건 정상 · 참고 ${other}건` : `통과 · ${ok}건 모두 정상`,
    networkTestFailed: n => n ? `주소 ${n}개에 연결하지 못했습니다` : "실패",
    networkTestFixFirst: "설정을 먼저 고치세요", networkTestLive: "진행 단계와 로그",
    networkTestApprove: "확인하고 테스트 시작",
    networkTestAsk: (rg, sub) => `구독 ${sub}의 리소스 그룹 ${rg}에 네트워크 리소스와 임시 컨테이너를 만듭니다. 비용이 발생할 수 있습니다.`,
    copyFirewall: "방화벽 주소 복사", copyBlocked: "막힌 주소 복사", networkDetailTitle: "네트워크 담당자에게 전달할 상세 내용", copyNetworkDetail: "상세 내용 복사", downloadExcel: "엑셀 다운로드",
    dryRunHelp: "만들 리소스를 Azure가 허용하는지 미리 물어봅니다. 정책, 이름, 리전, 크기, 할당량, 데이터베이스, 릴리스를 확인하며 아무것도 바꾸지 않습니다. 배포도 같은 확인부터 시작합니다.",
    dryRunStart: "드라이런 시작", dryRunAgain: "다시 실행", dryRunClean: "문제 없음 · Azure 변경 0건", dryRunNotes: count => `확인할 내용 ${count}건 · Azure 변경 0건`, dryRunResults: count => `확인한 항목 ${count}개`, dryRunStale: "마지막 실행 뒤에 입력이 바뀌었습니다",
    deployHeading: "실제 배포", deployOpen: "배포 시작", deployAnyway: "그래도 배포",
    deployDesc: (n, time) => [n ? `Azure 리소스 ${n}개를 만듭니다.` : "Azure 리소스를 만듭니다.", time ? `${time} 걸립니다.` : "", "중단한 뒤 이어서 할 수 있습니다."].filter(Boolean).join(" "),
    deployWaitTest: "테스트가 끝나면 시작할 수 있습니다. 바로 배포하려면 테스트를 중단하세요.", deployWaitPlan: "계획을 다시 만들면 시작할 수 있습니다.",
    deployUntested: "네트워크 테스트를 아직 하지 않았습니다. 배포가 설치하면서 테스트하고, 앱 시작에 필요한 주소를 방화벽이 막고 있으면 최대 1시간 기다립니다.",
    deployUnproven: "테스트로 네트워크를 확인하지 못했습니다. 배포가 다시 테스트하고, 앱 시작에 필요한 주소를 방화벽이 막고 있으면 최대 1시간 기다립니다.",
    deployLikelyFails: "이대로 배포하면 실패할 가능성이 높습니다. 위의 문제를 먼저 해결하는 것이 좋습니다.",
    deployAsk: "배포를 시작할까요?", deployAskUntested: "네트워크 테스트 없이 배포할까요?", deployAskUnproven: "네트워크를 확인하지 못한 채로 배포할까요?", deployAskFails: "문제가 있는 채로 배포할까요?",
    deployAskUntestedRisk: "배포가 설치하면서 네트워크를 테스트합니다. 앱 시작에 필요한 주소를 방화벽이 막고 있으면 최대 1시간 기다리고, 주소를 허용하면 스스로 이어서 진행합니다. 테스트를 먼저 하면 약 2분 만에 미리 알 수 있습니다.",
    deployAskText: (rg, region, sub, n) => `구독 ${sub}의 리소스 그룹 ${rg}(${region})에 실제 리소스${n ? ` ${n}개` : ""}를 만듭니다. 비용이 발생합니다.`,
    deployTestFirst: "테스트 먼저 하기", approveUntested: "테스트 없이 배포 시작",
    installationReport: "이 설치를 Release Hub에 알리기",
    installationReportNote: hub => `설치가 끝나면 구독 ID, 버전, 리전과 설치를 구분하는 해시를 ${hub}에 보냅니다. 이후 업데이트도 이 선택을 따릅니다.`,
    installationSerialOpen: "고객 설치 시리얼 입력 (선택)",
    refSettings: "전체 설정 보기", refSettingsNote: "구독, 리전, 태그, 읽기 권한, AI 모델",
    documentHeading: "네트워크 문서", documentTag: "설치 전에 받기 권장",
    documentHelp: "먼저 네트워크 담당자에게 전달하세요. 아키텍처 다이어그램, 설치와 운영과 업데이트에 열어야 할 주소, DNS 설정, 필요한 권한이 모두 있어 방화벽 요청을 한 번에 끝낼 수 있습니다. 받지 않아도 설치할 수 있습니다.",
    documentCopy: "방화벽 요청문 복사", documentDownload: "문서 내려받기",
    documentRange: "VNet의 IP 대역을 아직 정하지 않아 요청문에 대역이 없습니다. 2단계에서 먼저 입력하세요.",
    documentFeatures: "연결할 기능 고르기", documentFeaturesCount: n => `${n}개 선택`,
    documentFeaturesHelp: "고른 기능의 주소만 요청에 들어갑니다. 나중에 쓸 기능도 함께 고르세요. 추가로 열 때마다 요청을 다시 해야 합니다.",
    refNetwork: "네트워크 구성도와 방화벽 목록", refRules: n => `규칙 ${n}건`, refNames: n => `${n}개`,
    networkTestHeading: "네트워크 테스트",
    networkTestHelpRecommended: "방화벽이 필요한 주소를 막는지 배포 전에 찾습니다. 여기서 만든 네트워크는 배포에서 다시 사용합니다.",
    networkTestHelpOptional: "VNet과 NAT 게이트웨이를 만든 뒤 임시 컨테이너에서 필요한 주소에 접속해 봅니다. NAT 경로 자체는 이 결과로 입증되지 않습니다.",
    networkTestBlocked: "네트워크를 테스트하기 전에 2단계에서 아래 실패 항목을 고치세요. 아직 아무것도 만들지 않았습니다.",
    networkTestAfter: {
      time: "약 2~5분", run: "네트워크 다시 테스트",
      help: resume => `방화벽이 필요한 주소를 막아서 멈췄을 수 있습니다. 설치 기록과 '${resume}'은 그대로 남습니다.`,
      blocked: "이 상태로 다시 시작하면 같은 단계에서 또 멈출 수 있습니다. 방화벽에서 아래 주소의 아웃바운드 TCP 443을 허용하고 VNet 대역의 주소 변환(SNAT)을 확인한 뒤 다시 테스트하세요.",
      passed: resume => `필요한 주소에는 모두 접속됩니다. 위의 안내를 확인한 뒤 '${resume}'을 누르세요.`,
    },
    preflightChecking: "입력한 값을 점검하고 있습니다. 최대 1분 정도 걸립니다.",
    preflightCheckingPill: "점검 중",
    namingTokenInvalid: fields => `${fields}: 영문자와 숫자만 쓸 수 있습니다.`,
    networkTestNeedsLive: "이 서버는 리소스를 만들 수 없어 여기서 네트워크를 테스트할 수 없습니다. 테스트하려면 FDAI_BOOTSTRAP_EXECUTE=1로 다시 시작하세요.",
    networkTestRun: "테스트 시작",
    networkTestAgain: "다시 테스트",
    networkTestResults: "테스트 결과", networkTestResultsLive: "지금까지의 결과",
    connectionRestored: seconds => `Hub 연결이 ${seconds}초 만에 복구되었습니다.`,
    networkTestStep: { prepare: "로그인과 리소스 그룹 확인", hub: "허브, 피어링 권한, 다음 홉 확인", vnet: "VNet 만들기", peering: "VNet을 허브에 연결", route: "아웃바운드 경로 설정", subnets: "서브넷 만들기", probe: "VNet 안에 임시 컨테이너 시작", channels: "VNet 안에서 필요한 모든 주소에 접속 (최대 3분)", cleanup: "임시 컨테이너 삭제" },
    referenceMark: "참고사항",
    dryRunLivePreparing: "계획 준비 중…",
    networkTestStop: "테스트 중단",
    networkTestNone: "약 2분", networkTestStale: "입력이 바뀜: 다시 테스트하세요", 
    networkTestUnverified: "확인하지 못함", networkTestCancelled: "중지됨",
    applyNewNetworkPlan: "이 네트워크 모드로 설정 화면 열기",
    privatePlanNeeded: "아웃바운드 경로를 선택한 뒤 새 계획을 만드세요.",
    consoleAllowedCidrsLabel: "콘솔 HTTPS 허용 IP CIDR (선택)",
    consoleAllowedCidrsHelp: "엄격한 IP 제한이 필요하지 않으면 비워 두세요 (콘솔은 이미 Entra ID 로그인으로 보호됩니다). 입력 시 반드시 브라우저/사내 공인 출구 IP를 입력하고, Jumpbox VM IP나 사설 VNet CIDR은 넣지 마세요 (허용 외 브라우저는 HTTP 403 RBAC: access denied 발생).",
    consoleIpAllowlistTitle: "콘솔 HTTPS IP 허용 목록 적용됨",
    consoleIpAllowlistDesc: "아래 허용된 공인 CIDR의 브라우저만 콘솔에 접속할 수 있습니다. 다른 IP의 브라우저에서 접속하면 Azure Container Apps Envoy가 HTTP 403 'RBAC: access denied'를 반환합니다(Entra/Azure RBAC 권한 오류가 아니라 IP 필터입니다). 아래 CLI로 현재 규칙 조회, 내 PC 공인 IP 추가 또는 제한 해제를 수행하세요:",
    copyConsoleIpAllowlistCli: "IP 허용 규칙 CLI 복사",
    invalidPrivateDnsRg: "기존 Private DNS 영역이 있는 유효한 Azure 리소스 그룹 이름을 입력하세요.",
    invalidAllowedCidrs: "쉼표로 구분된 공인 IPv4 CIDR을 입력하세요 (예: 203.0.113.0/24). 사설/VNet CIDR(10.x, 172.16-31.x, 192.168.x)은 사용할 수 없습니다.",
    aksPrivateCidrTooSmall: "AKS Private Endpoint 모드에서는 /24 이상의 VNet CIDR이 필요합니다 (예: 10.42.0.0/24).",
    railResourceGroup: "리소스 그룹",
    reviewTargetVnet: "가상 네트워크 (VNet)",
    vnetAutoName: "자동 생성",
    vnetAutoCidr: "빈 /24 자동 선택",
    vnetSectionTitle: "FDAI VNet",
    vnetNameLabel: "FDAI VNet 이름",
    vnetModeAuto: "기본 자동 생성",
    vnetModeCustom: "사용자 지정 VNet",
    orgPrefixCardTitle: "조직(Prefix) · 리소스 명명 규칙",
    namingBadgeCaf: "기본 CAF",
    namingPresetsAria: "명명 규칙 프리셋",
    namingPresetCaf: "기본 CAF",
    namingPresetOrg: "조직 표준",
    namingPresetTemplate: "커스텀 템플릿",
    namingEnvLabel: "환경 코드 (선택)",
    openNamingDetails: "전체 리소스 이름 · 템플릿 설정 ▾",
    namingExportBtn: "JSON 내보내기",
    namingImportBtn: "JSON 불러오기",
    namingSystemShortLabel: "시스템 약어 (선택)",
    namingDelimiterLabel: "구분자",
    delimHyphen: "하이픈 (-)",
    delimUnderscore: "언더스코어 (_)",
    delimNone: "구분자 없음",
    namingTemplatesTitle: "카테고리별 커스텀 템플릿 (토큰 순서 자유 조합)",
    namingTokensLabel: "토큰 삽입:",
    tplDefaultLabel: "기본 리소스 (RG, VNet, DB, AKS, UAMI, LAW)",
    tplSubnetLabel: "서브넷 (ACA, PE, AKS)",
    tplContainerAppLabel: "Container Apps · Job (최대 32자)",
    tplAlphanumericLabel: "영숫자 전용 (ACR, Storage)",
    namingColLen: "길이",
    namingSectionTitle: "리소스 명명 규칙 및 생성 전 전체 리소스 이름 사전 확인",
    namingModeCaf: "기본 Microsoft CAF",
    namingModeCustom: "조직 커스텀 명명 규칙",
    namingResetOverrides: "수동 수정 초기화",
    namingPatternHint: "기본 조직 패턴: [조직]-[시스템]-[자원타입]-[역할]-[환경]-[업무]-[관리]-[망구분] (빈 항목 생략, ACR·스토리지·AKS 노드풀은 영숫자 자동 정규화).",
    namingOrgLabel: "조직 / Prefix 코드",
    namingSystemLabel: "시스템 코드",
    namingWorkloadLabel: "업무용 코드",
    namingMgmtLabel: "관리용 코드",
    namingZoneLabel: "망 구분 코드 (선택)",
    namingPrefixLabel: "추가 접두사 (선택)",
    namingPostfixLabel: "접미사 Postfix (선택)",
    namingTypeCodesTitle: "그 밖의 리소스 약어 (rg, vnet, cr, psql, cae, ca, caj, log 등)",
    namingAbbrTitle: "리소스 약어",
    namingAbbrAll: "전체 약어 보기 ▾",
    namingAbbrHelp: "이름에서 리소스 종류를 나타내는 짧은 단어입니다. 여기서 바꾸면 같은 종류의 이름이 모두 바뀝니다.",
    namingAbbrSubnet: "서브넷",
    namingAbbrPsc: "Private Service 연결",
    namingAbbrStorage: "스토리지 계정",
    namingAbbrOffer: (from, to, count) => `약어 "${from}"을(를) "${to}"(으)로 바꿨습니다. 같은 종류의 나머지 이름 ${count}개에도 적용할까요?`,
    namingAbbrApply: "모두 적용",
    namingAbbrKeep: "이 이름만",
    namingPreviewHeading: "생성될 전체 Azure 리소스 이름 미리보기 (생성 전 개별 수정 가능)",
    namingColResource: "리소스",
    namingColName: "생성될 이름",
    namingColStatus: "검증",
    namingColSource: "출처",
    reviewPlannedHeading: "만들 리소스 이름",
    reviewPlannedHelp: "아래에 표시된 정확한 리소스 이름으로 생성됩니다. 승인 시 이 이름 목록이 계획 다이제스트에 잠금됩니다.",
    invalidNamingToken: "소문자 영문과 숫자만 입력하세요 (접두사/접미사는 '-' 허용).",
    invalidPlannedNames: "Azure 명명 규칙에 맞지 않는 리소스 이름이 있습니다.",
    vnetCidrLabel: "FDAI VNet 대역 (CIDR, 선택)",
    vnetCidrHelp: "비워 두면 설치할 때 빈 /24 대역을 자동으로 할당합니다. 직접 정하려면 사설 IPv4 CIDR(/16~/25)을 입력하세요. 설치한 뒤에는 바꾸기 어렵습니다.",
    vnetHelp: "조직 Prefix 또는 Microsoft CAF 규칙으로 자동 생성됩니다. 필요하면 직접 수정하세요.",
    invalidVnetCidr: "/16~/25 사설 IPv4 CIDR을 입력하세요 (예: 10.42.0.0/24).",
    reservedVnetCidr: "172.30.0.0/16과 172.31.0.0/16은 Azure 예약 대역입니다. 다른 대역을 입력하세요 (예: 10.42.0.0/24).",
    vnetCidrInUse: "선택한 허브에 연결된 VNet {vnet}에서 이미 {cidr} 대역을 사용합니다. 다른 대역을 입력하세요{example}.",
    vnetCidrInUseExample: " (예: {free})",
    invalidVnetName: "영문, 숫자, - _ . 만 사용 (최대 64자).",
    resourceGroupLabel: "설치 리소스 그룹",
    resourceGroupHelp: "기본 이름이 자동 생성되며, 해당 리소스 그룹이 없으면 배포 시 자동으로 생성됩니다. 원하는 이름으로 수정하거나 기존 리소스 그룹 이름을 입력할 수 있습니다.",
    rgModeAuto: "기본 자동 생성", rgModeCustom: "사용자 지정 · 없으면 자동 생성", rgResetAuto: "기본값 복원",
    invalidResourceGroup: "영문 또는 숫자로 시작해야 하며, 1~90자의 영문·숫자·'.'·'_'·'-'·'('·')'만 사용할 수 있습니다 (마침표 종료 및 '..' 불가).",
    navPrev: "이전 단계", navNext: "다음 단계", navPrevConnect: "이전: Azure 연결", navPrevEditTarget: "이전: 설치 대상 수정",
    navPrevInspect: "이전: 배포 내역 보기", navNextTarget: "다음: 설치 대상 선택", navNextReady: "다음: 설치 완료",
    navLockedWorking: "배포가 진행 중에는 이전 단계로 이동할 수 없습니다.",
    reviewTechSummary: "기술 세부 정보 · 검증 다이제스트 보기",
    reviewId: "검토 항목", digest: "계획 다이제스트", expires: "만료 시각",
    approveLive: "확인하고 배포 시작", decline: "계획 취소", recovery: "다른 방법",
    installationSerial: "고객 설치 시리얼 (선택)",
    installationSerialNote: "등록을 위해 승인한 테넌트와 구독을 Release Hub에 보냅니다. 사용권을 활성화하지는 않습니다.",
    reviewTargetTenant: "Azure 테넌트",
    resourceTagsLabel: "Azure 리소스 태그 (선택)",
    resourceTagsHelp: "리소스 그룹 및 생성되는 Azure 리소스에 적용할 쉼표 구분 key=value 태그입니다 (Azure Policy 필수 태그 정책 대응).",
    invalidResourceTags: "태그는 빈 값 없이 쉼표 구분 key=value 형식으로 입력하세요 (예: env=prd, service=fdai).",
    applyDetectedTags: "감지된 태그 키 채우기",
    reviewTargetTags: "Azure 리소스 태그",
    recoveryTagsLabel: "필수 Azure 태그 입력 (key=value, 쉼표 구분)",
    recoveryTagsHelp: "아래 태그를 수정한 뒤 '변경 적용 후 이어서 진행'을 누르면 초기화 없이 바로 다시 진행합니다.",
    recoveryTagsIncomplete: "계속 진행하기 전에 모든 필수 태그 값을 비우지 말고 입력하세요 (예: env=prd, service=fdai).",
    recoveryEntraAppIdLabel: "출력된 앱 ID를 입력하세요",
    recoveryRegionLabel: "허용 Azure 리전 선택",
    recoveryRegionHelp: "정책이 허용하는 Azure 리전을 선택한 뒤 초기화 없이 바로 이어서 진행합니다.",
    recoveryNetworkLabel: "네트워크 격리 모드 선택",
    recoveryNetworkHelp: "사설 네트워크에는 아웃바운드 경로가 필요하므로, 선택하면 새 계획을 만들 수 있도록 설정 화면이 열립니다.",
    applyContinueResume: "변경 적용 후 이어서 진행",
    applyContinueDryRun: "변경 적용 후 드라이런 재검증",
    dryRunPolicyPhase: "드라이런 정책 확인 필요",
    dryRunStoppedPhase: "드라이런 중단: 설정 수정 필요",
    
    
    
    
    
    recoveryHelp: "대상이나 리전을 바꾸려면 설정을 초기화하고 Bootstrap을 중지한 다음 검토된 시작 옵션으로 다시 실행하세요.",
    inspect: "저장된 상태 점검", resume: "다시 시작", reset: "설정 초기화", readyTitle: "설치가 끝났습니다",
    
    openConsole: "FDAI Console 열기", copyConsoleUrl: "주소 복사", copiedConsoleUrl: "복사됨!",
    consoleUnavailable: "안전한 HTTPS Console 주소가 없습니다. 진행하기 전에 배포 상태를 점검하세요.",
    targetSubscription: "대상 구독", bindExecTitle: "Phase-2 Entra 연결 (별도 작업)",
    orphanRunningTitle: "이전 배포가 아직 실행 중입니다",
    orphanRunningHelp: "이 Lifecycle Hub가 재시작되기 전에 시작된 배포 스크립트가 아직 실행 중입니다. 완료되거나 중지할 때까지 이어서 설치할 수 없습니다.",
    orphanLockedHelp: "다른 Lifecycle Hub 프로세스가 이 배포 체크포인트를 아직 보유하고 있습니다. 여기서 재개하기 전에 해당 Hub를 사용하거나 종료하세요. 그때까지 이어서 설치할 수 없습니다.",
    killOrphanBtn: "남은 배포 중지",
    killOrphanPrompt: "남은 배포 스크립트를 종료하려면 STOP 을 입력하세요 (SIGTERM 후 유예 시간이 지나면 SIGKILL):",
    killOrphanConfirmBtn: "중지 확인",
    stopSummaryResources: "중단할 때 만들던 리소스",
    stopSummaryStage: "진행 중이던 단계", stopSummaryNoStage: "진행 중이던 단계가 없습니다.",
    reviewPolicyOverrides: "Azure Policy 기반 배포 옵션",
    reviewPolicyOverridesHelp: "Azure Policy 할당 때문에 배포 명령에 아래 옵션이 추가됩니다. 계획을 승인하면 이 옵션도 함께 승인됩니다.",
    executionNotesTitle: "완료 참고 사항",
    runWaitTitle: "방화벽이 열리기를 기다리고 있습니다",
    runWaitText: (hosts, range, hop, left) => `방화벽(${hop})이 ${hosts} 주소를 막고 있습니다. ${range}에서 이 주소로 가는 TCP 443을 허용하세요. 허용하면 보통 2분 안에 스스로 이어집니다. 앞으로 ${left}분 더 기다립니다.`,
    next: "검토, 적용, 검증", nextReview: "실제 계획, 변경 불가능한 다이제스트, 범위, 확인 문구를 검토합니다.",
    nextApply: "각 단계를 별도로 승인하고 보고된 진행 상황을 확인합니다.",
    nextVerify: "권위 있는 관측으로 준비 완료를 검증한 후에만 Console을 엽니다.",
    disconnect: "다시 연결해도 같은 작업을 조회합니다. 이 페이지를 닫아도 작업이 취소되거나 새 설치가 요청되지 않습니다.",
    scope: "설치 범위", enrollment: "설치만으로 이 대상이 관리형 수명 주기에 등록되거나 관리형 수명 주기의 준비 완료가 검증되지는 않습니다.",
    offline: "이 화면은 오프라인 설치를 지원하지 않습니다. 기존의 서명된 오프라인 CLI 설치 절차는 그대로 유지됩니다.",
    footer: "로컬 세션. 명시적 승인. 결과 검증.",
    licenseNote: "FDAI는 Business Source License 1.1로 제공됩니다. 운영 환경에서 사용하려면 FDAI 기여자의 상용 라이선스가 필요합니다.",
    licenseLink: "라이선스 전문",
    idle: "시작 전", working: "진행 중", reviewPhase: "승인 대기", ready: "준비 완료 검증됨", unverified: "준비 완료 미검증", dryRunVerified: "드라이런 완료",
    dryRunHeading: "드라이런",
    dryRunPolicyUnknown: "이 계정의 권한으로는 리소스 그룹이 Azure Policy에 맞는지 시험하지 못했습니다. 정책 때문에 설치가 멈출 수 있으며, 그때는 이 화면에 이유가 나오고 같은 단계부터 이어서 진행할 수 있습니다.",
    wlDisclosureTitle: "네트워크 · Private Endpoint · 방화벽 화이트리스트 미리보기",
    dryRunEnableLiveHint: "이 Hub에서 실제 Azure 리소스를 배포하려면 아래 명령으로 서버를 다시 시작하세요:",
    dryRunViewLogs: "로그 보기", dryRunEditTarget: "설치 대상 수정",
    copyCmd: "복사", copiedCmd: "복사됨!",
    blocked: "차단됨", failed: "실패", interrupted: "중단됨", disconnected: "상태 조회 불가",
    observed: "마지막 조회", network: "로컬 Hub에 연결할 수 없습니다. 요청을 자동으로 재시도하지 않았습니다. 다른 작업을 실행하기 전에 상태를 새로 고치세요.",
    uncertain: "요청 응답을 받지 못해 결과를 알 수 없습니다. 재개하기 전에 상태를 새로 고치거나 저장된 상태를 점검하세요. 새 설치를 요청하지 마세요.",
    auth: "설정 세션 인증에 실패했습니다. Hub 실행기에서 설정 화면을 다시 열어 로컬 세션을 시작하세요.",
    invalid: "Hub가 유효하지 않은 상태를 반환했습니다. 유효한 상태를 받기 전에는 작업을 실행할 수 없습니다.",
    requestFailed: "Hub가 요청을 거절했습니다. 상태를 새로 고치고 보고된 문제를 점검하세요.",
    tooLarge: "요청이 16 KiB를 초과했습니다. 입력 내용을 줄이세요.",
    tooLargeAction: "요청이 300 KiB를 초과했습니다. 입력 내용을 줄이거나 더 작은 Stencil JSON 파일을 사용하세요.",
    invalidKey: "최대 4 KiB의 공개 PEM 키만 입력하세요. 개인 키와 자격 증명은 허용되지 않습니다.",
    invalidCost: "월 비용 상한을 양의 정수로 입력하세요. 단위는 USD입니다.",
    keyRead: "공개 키 파일을 읽을 수 없습니다. 읽을 수 있는 공개 PEM 파일을 선택하세요.",
    themeToggle: "다크 / 라이트",
    railRuntime: "배포 런타임", railSubscription: "구독", railRegion: "대상 리전", railArtifacts: "아티팩트",
    notConnected: "연결되지 않음", signInFirst: "먼저 로그인하세요", signedImages: "릴리스 이미지", unavailable: "사용할 수 없음",
    rightsBefore: "설치 전에 필요", rightsLater: "설치는 되지만 관리자 도움이 필요", rightsNow: "지금 권한으로 가능",
    rightsRequest: "관리자에게 보낼 요청문", rightsRequestCopy: "요청문 복사",
    rightsSub: "Azure 리소스 만들기", rightsSubNo: "Azure 리소스 만들기: 이 계정으로는 할 수 없습니다. 구독이나 기존 리소스 그룹의 Contributor 권한이 필요합니다.",
    rightsRp: "Azure 리소스 공급자", rightsRpNo: names => `Azure 리소스 공급자 등록: ${names}`,
    rightsRole: "관리 ID에 역할 부여", rightsRoleNo: "관리 ID의 역할: 설치 중 한 번 멈추고 Azure 관리자가 실행할 명령을 보여 줍니다. 콘솔이 이미지와 시크릿을 읽는 데 필요한 역할입니다. 다른 역할은 설치 뒤에 부여해도 됩니다.",
    rightsWide: "이 리소스 그룹 밖의 관제: 이 계정으로는 읽기 역할을 부여할 수 없습니다. 관리자가 역할을 추가할 때까지 FDAI가 자기 리소스 그룹만 봅니다.",
    rightsApp: "콘솔 로그인용 앱 등록", rightsAppNo: "콘솔 로그인: 설치는 끝까지 되지만, Entra 관리자가 명령을 한 번 실행해야 로그인할 수 있습니다. 명령은 설치 마지막 화면에 나옵니다.",
    rightsAppUnknown: "콘솔 로그인: 이 계정으로 앱을 등록할 수 있는지 확인하지 못했습니다. 등록할 수 없어도 설치는 끝까지 되고, Entra 관리자가 실행할 명령이 마지막 화면에 나옵니다.",
    askIntro: (who, sub) => `요청: FDAI 설치에 필요한 권한\n설치 계정: ${who}\n대상 구독: ${sub}\n\n아래 권한은 설치하는 동안에만 필요하며, 설치가 끝나면 회수할 수 있습니다.`,
    askSub: "Azure: 대상의 Contributor. 리소스를 만드는 데 필요합니다.",
    askRole: "Azure: 대상의 Role Based Access Control Administrator. 설치가 FDAI 관리 ID에 좁은 역할을 부여하는 데 필요합니다. 이 역할을 주지 않으려면 설치가 멈출 때 나오는 명령을 관리자가 실행하면 됩니다.",
    askWide: "Azure: FDAI가 볼 구독 또는 관리 그룹의 Role Based Access Control Administrator. FDAI는 그곳에서 읽기 역할만 받습니다.",
    askRp: "Azure: 다음 리소스 공급자 등록",
    askApp: "Microsoft Entra ID: 설치하는 사람의 Application Developer 역할. 콘솔 로그인용 앱을 등록하는 데 필요합니다. 이 역할을 주지 않으려면 설치 마지막 화면에 나오는 명령을 관리자(Cloud Application Administrator, Application Administrator, Global Administrator 중 하나)가 실행하면 됩니다.",
    askAppMi: "Microsoft Entra ID: 앱을 등록할 수 있는 사람(Application Developer 이상)이 설치 화면에 나오는 명령을 한 번 실행합니다. 관리 ID에는 Entra 역할이 필요 없습니다.",
    blockedTitle: "회사 정책으로 로그인이 막힌 경우",
    blockedLead: "FDAI는 정책을 우회하지 않습니다. 정책 안에서 쓸 수 있는 방법 중 하나를 설치 전에 고르세요.", blockedNow: "조직의 정책이 이 로그인을 막았으므로 다시 시도해도 같습니다. 정책 안에서 쓸 수 있는 방법을 고르세요.",
    blockedMi: "이 VM의 관리 ID", blockedMiHelp: "Azure VM에서 개인 로그인 없이 설치합니다. 관리자가 이 관리 ID에 대상의 Azure 역할을 부여해야 하며, Entra 역할은 필요 없습니다. 조직에서 허용하는 방법인지 먼저 확인하세요.", blockedMiUse: "관리 ID 사용",
    blockedPc: "다른 컴퓨터", blockedPcHelp: "조직이 Azure CLI 로그인을 허용한 컴퓨터에서 Lifecycle Hub를 실행합니다. 비공개 네트워크에 설치한다면 그 컴퓨터가 대상 네트워크에 연결되어야 합니다.",
    blockedAsk: "관리자에게 예외 요청", blockedAskHelp: "어떤 정책이 막았는지는 관리자가 Entra 로그인 로그에서 확인합니다. 설치 기간 동안 예외를 둘지도 관리자가 정합니다.",
    blockedAskText: detail => `요청: FDAI 설치를 위한 Azure CLI 로그인 허용\n\naz login 로그인이 거부되었습니다.${detail ? `\n메시지: ${detail}` : ""}\nMicrosoft Entra 로그인 로그에서 어떤 정책이 막았는지 확인하고, 설치 계정과 이 컴퓨터에 대해 설치 기간 동안 예외가 가능한지 검토해 주세요.\n애플리케이션: Microsoft Azure CLI (04b07795-8ddb-461a-bbee-02f9e1bf7b46)`,
    permRequired: "필요한 Azure 권한 안내", permConnected: "Azure 계정 연결됨", permAutoConnected: "이 컴퓨터의 Azure 로그인으로 자동 연결됨", permVerified: "✓ 로그인 계정 및 필요 권한 검증 완료",
    permSplitBadge: "분리 권한(협업 설치) 모드",
    permSummaryDefault: "구독 리소스 배포(Contributor/Owner) · UAMI RBAC 위임 · 필수 리소스 공급자를 배포 전 사전 점검에서 확인합니다.",
    showPermDetails: "권한 상세 보기", hidePermDetails: "상세 접기",
    showRailSummary: "요약 상세 보기", hideRailSummary: "요약 상세 접기",
    permSubTitle: "구독 리소스 프로비저닝 권한",
    permSubDesc: "대상 리소스 그룹, VNet, ACR, ACA/AKS, PostgreSQL, 스토리지, 관리 ID 생성 (구독 또는 RG 범위 Contributor/Owner)",
    permUamiTitle: "Managed Identity RBAC 위임 권한",
    permUamiDesc: "워크로드 UAMI에 AcrPull, Reader 및 선택 관측·OpenAI 권한 할당 (Owner 또는 User Access Admin · Contributor는 1회 CLI 핸드오프 지원)",
    permEntraTitle: "참고사항: 콘솔 로그인용 Entra 앱",
    permEntraDesc: "이 권한이 없어도 설치를 시작할 수 있습니다. 계정으로 앱을 등록할 수 없으면 다른 설치를 모두 마친 뒤 마지막 화면에서 Entra 관리자가 실행할 명령을 안내합니다.",
    permRpTitle: "Azure Policy 및 필수 리소스 공급자",
    permRpDesc: "차단 Deny 정책 없음 · 선택한 런타임/DB 매트릭스 필수 리소스 공급자 등록 (UI 1클릭 등록 또는 구독 관리자 1회 CLI 지원)",
    permStateReady: "사전 점검 예정", permStateVerified: "✓ 검증 완료", permStateHandoff: "관리자 1회 핸드오프", permStateMissing: "권한/등록 필요",
    runtimePlatformLabel: "배포 런타임 아키텍처 (ACA vs AKS)", runtimePlatformAria: "배포 런타임 플랫폼",
    readOnlyTargetAria: "읽기 전용 배포 대상",
    runtimeAksTitle: "AKS (Azure Kubernetes Service)", recommendedTag: "권장 · 기본값",
    runtimeAksDesc: "격리된 실행기, NetworkPolicy, 전체 관측 토폴로지 및 프로덕션 표준 구성",
    runtimeAcaTitle: "ACA (Azure Container Apps)", managedTag: "Kubernetes",
    runtimeAcaDesc: "Kubernetes 클러스터 운영 없이 사용하는 관리형 Container Apps 런타임입니다. 키 없이 설치한 ACA는 관찰 전용으로 유지됩니다.",
    databasePlacement: "데이터베이스 배치", databaseModeLabel: "동일 리전 PostgreSQL 호스팅", databaseModeAria: "동일 리전 PostgreSQL 호스팅",
    dbManagedTitle: "Managed PostgreSQL Flexible Server", dbManagedTag: "AKS 기본",
    dbManagedDesc: "동일 리전에 배치되는 관리형 Azure PostgreSQL Flexible Server(SSL, 자동 백업, PITR)입니다.",
    dbSelfHostedTitle: "자체 호스팅 PostgreSQL 16 (pgvector)", selfHostedTag: "ACA 기본",
    dbSelfHostedDesc: "Managed PG SKU가 제한된 리전에서도 사용할 수 있는 ACA 내부 TCP 컨테이너 또는 AKS StatefulSet(Managed Disk PVC)입니다.",
    dbPostgresFlex: "PostgreSQL Flexible Server (권장)", dbPostgresAks: "AKS 클러스터 내부 PostgreSQL (비프로덕션)",
    dbHelp: "pgvector 및 서비스별 최소 권한 역할이 분리된 관리형 PostgreSQL Flexible Server입니다.",
    configSummaryTitle: "✓ Azure 연결 및 설치 대상 요약",
    showConfigForm: "설정 상세 보기", hideConfigForm: "설정 상세 접기", backToDeploy: "← 설치 · 연결",
    
    nextDirectUpdate: "버전 업데이트",
    readyNewInstall: "다른 환경 설치",
    nextEnrollAgent: "AKS 에이전트 연결", nextInstallations: "설치 현황 보기",
    guidedSummaryToggle: "고정 배포 세부 설정 · 비용 한도 보기",
    advancedDiagToggle: "사전 점검 · 진단 · 상세 안내",
    setupStepsAria: "설치 단계", reviewTargetBlueprintAria: "배포 대상 요약",
    toolchainAria: "로컬 CLI 도구", logLevelFilterAria: "로그 수준 필터", wizardNavAria: "설치 마법사 단계 이동", modalSafeCloseNote: "창을 닫아도 진행 중인 Azure 배포는 유지됩니다.",
  };
  const $ = id => (root === document ? document.getElementById(id) : root.querySelector(`[id="${id}"]`));
  const qs = sel => root.querySelector(sel);
  const qsa = sel => root.querySelectorAll(sel);
  const HUB_LOCALE_KEY = "fdai-lifecycle-hub-locale";
  const SETUP_LOCALE_KEY = "fdai_setup_locale";
  const HUB_THEME_KEY = "fdai-hub-theme";
  const initialQuery = new URLSearchParams(typeof options.search === "string" ? options.search : window.location.search);
  const optLang = options.locale === "ko" || options.locale === "en" ? options.locale : "";
  const queryLang = optLang || initialQuery.get("lang");
  let savedLocale = "";
  try {
    if (queryLang === "ko" || queryLang === "en") {
      savedLocale = queryLang;
      if (!embedded) {
        localStorage.setItem(HUB_LOCALE_KEY, queryLang);
        localStorage.setItem(SETUP_LOCALE_KEY, queryLang);
      }
    } else {
      savedLocale = localStorage.getItem(HUB_LOCALE_KEY) || localStorage.getItem(SETUP_LOCALE_KEY) || "";
    }
  } catch { savedLocale = queryLang === "ko" || queryLang === "en" ? queryLang : ""; }
  let userPickedLocale = savedLocale === "ko" || savedLocale === "en";
  let locale = userPickedLocale ? savedLocale : "en";
  const defaultDbModeForRuntime = rt => (rt === "container-apps" ? "self-hosted" : "managed");
  const dbModeFromPlacement = placement => {
    if (placement === "postgres-flex") return "managed";
    if (placement === "postgres-aca" || placement === "postgres-aks") return "self-hosted";
    return "";
  };
  const applyDatabaseMode = mode => {
    const dbInput = qs(`input[name="database-mode"][value="${escapeAttrValue(mode)}"]`);
    if (dbInput) {
      dbInput.checked = true;
      if ($("card-db-managed")) $("card-db-managed").classList.toggle("is-selected", mode === "managed");
      if ($("card-db-self-hosted")) $("card-db-self-hosted").classList.toggle("is-selected", mode === "self-hosted");
    }
  };
  const applyRuntimePlatform = rt => {
    if (rt !== "aks" && rt !== "container-apps") return;
    const rtInput = qs(`input[name="runtime-platform"][value="${escapeAttrValue(rt)}"]`);
    if (rtInput) {
      rtInput.checked = true;
      if ($("card-runtime-aks")) $("card-runtime-aks").classList.toggle("is-selected", rt === "aks");
      if ($("card-runtime-aca")) $("card-runtime-aca").classList.toggle("is-selected", rt === "container-apps");
    }
  };
  const qTarget = initialQuery.get("target");
  let installTargetManuallyEdited = false;
  if (qTarget === "console" || qTarget === "lifecycle-hub") {
    const targetInput = qs(`input[name="install-target"][value="${escapeAttrValue(qTarget)}"]`);
    if (targetInput) {
      targetInput.checked = true;
      installTargetManuallyEdited = true;
    }
  }
  const qRuntime = initialQuery.get("runtime");
  let runtimeManuallyEdited = false;
  if (qRuntime === "aks" || qRuntime === "container-apps") {
    applyRuntimePlatform(qRuntime);
    runtimeManuallyEdited = true;
  }
  const activeInitialRuntime = qs('input[name="runtime-platform"]:checked')?.value || "container-apps";
  const qDb = initialQuery.get("database");
  let dbManuallyEdited = false;
  if (qDb === "managed" || qDb === "self-hosted") {
    applyDatabaseMode(qDb);
    dbManuallyEdited = true;
  } else {
    applyDatabaseMode(defaultDbModeForRuntime(activeInitialRuntime));
  }
  const qEdition = initialQuery.get("edition");
  let editionManuallyEdited = false;
  if (qEdition && $("edition-select")) {
    const hasOpt = Array.from($("edition-select").options).some(opt => opt.value === qEdition);
    if (hasOpt) {
      $("edition-select").value = qEdition;
      editionManuallyEdited = true;
    }
  }
  const rawQueryRegion = (initialQuery.get("region") || "").trim().toLowerCase();
  const qRegion = /^[a-z0-9]{2,32}$/.test(rawQueryRegion) ? rawQueryRegion : "";
  const POPULAR_AZURE_REGIONS = [
    "koreacentral", "koreasouth", "japaneast", "japanwest",
    "eastasia", "southeastasia", "eastus", "eastus2",
    "westus2", "westus3", "centralus", "westeurope",
    "northeurope", "swedencentral", "uksouth", "australiaeast",
  ];
  const AZURE_REGION_LABELS = {
    australiaeast: ["Australia East", "호주 동부"],
    australiacentral: ["Australia Central", "호주 중부"],
    australiacentral2: ["Australia Central 2", "호주 중부 2"],
    australiasoutheast: ["Australia Southeast", "호주 남동부"],
    austriaeast: ["Austria East", "오스트리아 동부"],
    belgiumcentral: ["Belgium Central", "벨기에 중부"],
    brazilsouth: ["Brazil South", "브라질 남부"],
    brazilsoutheast: ["Brazil Southeast", "브라질 남동부"],
    canadacentral: ["Canada Central", "캐나다 중부"],
    canadaeast: ["Canada East", "캐나다 동부"],
    centralindia: ["Central India", "인도 중부"],
    centralus: ["Central US", "미국 중부"],
    chilecentral: ["Chile Central", "칠레 중부"],
    eastasia: ["East Asia", "동아시아"],
    eastus: ["East US", "미국 동부"],
    eastus2: ["East US 2", "미국 동부 2"],
    francecentral: ["France Central", "프랑스 중부"],
    francesouth: ["France South", "프랑스 남부"],
    germanynorth: ["Germany North", "독일 북부"],
    germanywestcentral: ["Germany West Central", "독일 서중부"],
    indonesiacentral: ["Indonesia Central", "인도네시아 중부"],
    israelcentral: ["Israel Central", "이스라엘 중부"],
    italynorth: ["Italy North", "이탈리아 북부"],
    japaneast: ["Japan East", "일본 동부"],
    japanwest: ["Japan West", "일본 서부"],
    koreacentral: ["Korea Central", "한국 중부"],
    koreasouth: ["Korea South", "한국 남부"],
    malaysiawest: ["Malaysia West", "말레이시아 서부"],
    mexicocentral: ["Mexico Central", "멕시코 중부"],
    newzealandnorth: ["New Zealand North", "뉴질랜드 북부"],
    northcentralus: ["North Central US", "미국 중북부"],
    northeurope: ["North Europe", "북유럽"],
    norwayeast: ["Norway East", "노르웨이 동부"],
    norwaywest: ["Norway West", "노르웨이 서부"],
    polandcentral: ["Poland Central", "폴란드 중부"],
    qatarcentral: ["Qatar Central", "카타르 중부"],
    southafricanorth: ["South Africa North", "남아프리카 북부"],
    southafricawest: ["South Africa West", "남아프리카 서부"],
    southcentralus: ["South Central US", "미국 중남부"],
    southeastasia: ["Southeast Asia", "동남아시아"],
    southindia: ["South India", "인도 남부"],
    spaincentral: ["Spain Central", "스페인 중부"],
    swedencentral: ["Sweden Central", "스웨덴 중부"],
    switzerlandnorth: ["Switzerland North", "스위스 북부"],
    switzerlandwest: ["Switzerland West", "스위스 서부"],
    taiwannorth: ["Taiwan North", "대만 북부"],
    uaecentral: ["UAE Central", "UAE 중부"],
    uaenorth: ["UAE North", "UAE 북부"],
    uksouth: ["UK South", "영국 남부"],
    ukwest: ["UK West", "영국 서부"],
    westcentralus: ["West Central US", "미국 중서부"],
    westeurope: ["West Europe", "서유럽"],
    westindia: ["West India", "인도 서부"],
    westus: ["West US", "미국 서부"],
    westus2: ["West US 2", "미국 서부 2"],
    westus3: ["West US 3", "미국 서부 3"],
  };
  let regionManuallyEdited = false;
  let lastRegionOptionsKey = "";
  const formatRegionOptionLabel = slug => {
    const entry = AZURE_REGION_LABELS[slug];
    if (!entry) return slug;
    return locale === "ko" ? `${slug} — ${entry[1]} (${entry[0]})` : `${slug} — ${entry[0]}`;
  };
  const syncRegionSelect = targetRegion => {
    const sel = $("region");
    if (!sel) return;
    const rawRegions = Array.isArray(status?.supported_matrix?.regions) && status.supported_matrix.regions.length > 0
      ? status.supported_matrix.regions.map(r => String(r || "").trim().toLowerCase()).filter(Boolean)
      : Object.keys(AZURE_REGION_LABELS);
    const regionSet = new Set(rawRegions);
    const desired = String(targetRegion || "").trim().toLowerCase();
    if (desired) regionSet.add(desired);
    const popular = POPULAR_AZURE_REGIONS.filter(r => regionSet.has(r));
    const popularSet = new Set(popular);
    const others = Array.from(regionSet).filter(r => !popularSet.has(r)).sort();
    const optionsKey = `${locale}|${popular.join(",")}|${others.join(",")}`;
    if (optionsKey !== lastRegionOptionsKey) {
      const prevVal = sel.value;
      sel.replaceChildren();
      const mkOpt = slug => {
        const opt = document.createElement("option");
        opt.value = slug;
        opt.textContent = formatRegionOptionLabel(slug);
        return opt;
      };
      if (popular.length > 0) {
        const grpPop = document.createElement("optgroup");
        grpPop.label = locale === "ko" ? "주요 리전" : "Popular regions";
        popular.forEach(slug => grpPop.append(mkOpt(slug)));
        sel.append(grpPop);
      }
      if (others.length > 0) {
        const grpAll = document.createElement("optgroup");
        grpAll.label = locale === "ko" ? "기타 지원 Azure 리전" : "All supported Azure regions";
        others.forEach(slug => grpAll.append(mkOpt(slug)));
        sel.append(grpAll);
      }
      lastRegionOptionsKey = optionsKey;
      if (prevVal && regionSet.has(prevVal)) sel.value = prevVal;
    }
    if (desired && !regionManuallyEdited && document.activeElement !== sel) {
      if (sel.value !== desired && regionSet.has(desired)) {
        sel.value = desired;
      }
    }
  };
  let pendingFreshLaunchReset = initialQuery.get("fresh") === "1";
  const resolveActiveRegion = () => {
    const phase = status?.phase || "";
    const hasActiveDeployment = phase === "working" || phase === "review";
    if (hasActiveDeployment) {
      const reviewRegion = status?.review?.target?.region;
      if (reviewRegion) return reviewRegion;
      const telRegion = status?.telemetry?.region;
      if (telRegion) return telRegion;
    }
    const selVal = ($("region")?.value || "").trim().toLowerCase();
    if (regionManuallyEdited && selVal) return selVal;
    if (qRegion && phase !== "ready") return qRegion;
    return status?.review?.target?.region || status?.telemetry?.region || status?.guided_profile?.region || selVal || "koreacentral";
  };
  const updateThemeToggleUi = () => {
    const btn = $("theme-toggle");
    if (!btn) return;
    const isDark = !embedded
      ? document.documentElement.dataset.theme === "dark" || document.body.dataset.theme === "dark"
      : root instanceof HTMLElement && root.dataset.theme === "dark";
    btn.setAttribute("aria-pressed", String(isDark));
    btn.textContent = isDark
      ? (locale === "ko" ? "☾ 다크" : "☾ Dark")
      : (locale === "ko" ? "☀ 라이트" : "☀ Light");
    btn.title = isDark
      ? (locale === "ko" ? "라이트 테마로 전환" : "Switch to light theme")
      : (locale === "ko" ? "다크 테마로 전환" : "Switch to dark theme");
  };
  const applySharedTheme = next => {
    const dark = next === "dark";
    if (!embedded) {
      document.documentElement.dataset.theme = dark ? "dark" : "light";
      if (dark) document.body.dataset.theme = "dark";
      else delete document.body.dataset.theme;
    } else if (root instanceof HTMLElement) {
      root.dataset.theme = dark ? "dark" : "light";
    }
    updateThemeToggleUi();
  };
  if (!embedded) {
    try {
      const savedTheme = localStorage.getItem(HUB_THEME_KEY);
      if (savedTheme === "dark" || savedTheme === "light") applySharedTheme(savedTheme);
      else updateThemeToggleUi();
    } catch { updateThemeToggleUi(); }
  }
  let status = null, csrf = "", connected = false, pending = false, loading = false;
  let authenticating = false, sessionVersion = 0, commandCount = 0, statusTask = null;
  let timer = null, liveTickerTimer = null, observedAt = null, reviewKey = "", accountKey = "", noticeKey = "", noticeDetail = "";
  let baseElapsedSeconds = null, baseElapsedObservedMs = 0, userPickedAuthMode = false;
  function isManagedIdentityPrincipal(principal) {
    const p = typeof principal === "string" ? principal.trim() : "";
    if (!p) return false;
    return p.toLowerCase() === "userassignedidentity" ||
      p.toLowerCase() === "systemassignedidentity" ||
      p.toLowerCase().startsWith("msi@");
  }
  function isManagedIdentityAccount(account) {
    if (!account || typeof account !== "object") return false;
    if (account.is_managed_identity === true) return true;
    if (isManagedIdentityPrincipal(account.user)) return true;
    return typeof account.assigned_identity_info === "string" && account.assigned_identity_info.trim().length > 0;
  }
  function formatAzureIdentityLabel(account, userStr) {
    const rawUser = typeof userStr === "string" ? userStr.trim() : "";
    if (isManagedIdentityAccount(account) || isManagedIdentityPrincipal(rawUser)) {
      const miInfo = typeof account?.assigned_identity_info === "string" ? account.assigned_identity_info.trim() : "";
      const base = locale === "ko" ? "VM 관리 ID (UAMI)" : "VM Managed Identity (UAMI)";
      return miInfo && !miInfo.toLowerCase().startsWith("msi@") ? `${base} (${miInfo})` : base;
    }
    return rawUser;
  }
  function parseDurationToSeconds(str) {
    if (typeof str !== "string" || !str.trim()) return null;
    const h = str.match(/(\d+)\s*h/i);
    const m = str.match(/(\d+)\s*m(?!s)/i);
    const s = str.match(/(\d+)\s*s/i);
    if (!h && !m && !s) return null;
    return (h ? Number(h[1]) * 3600 : 0) + (m ? Number(m[1]) * 60 : 0) + (s ? Number(s[1]) : 0);
  }
  function updateLiveIndicators() {
    const working = connected && status?.phase === "working";
    const orphanRunning = connected && status?.execution?.status === "still_running";
    const liveTicking = working || orphanRunning;
    renderNetworkTestNow();
    renderPlanTime();
    renderLiveTail();
    if (working) setText("live-heartbeat", `· ${text("runUpdated")(observedAt ? Math.max(0, Math.floor((Date.now() - observedAt.getTime()) / 1000)) : 0)}`);
    else if (status?.phase === "working") setText("live-heartbeat", `· ${text("disconnected")}`);
    if (liveTicking) {
      const execStarted = status?.execution?.started_at;
      if (typeof execStarted === "string" && execStarted && !status?.execution?.finished_at) {
        const liveStr = formatElapsedBetween(execStarted, null);
        if (liveStr) setText("fact-elapsed", text("runElapsed")(spoken(liveStr)));
      } else if (baseElapsedSeconds !== null && baseElapsedObservedMs > 0) {
        const delta = Math.max(0, Math.floor((Date.now() - baseElapsedObservedMs) / 1000));
        const liveStr = formatDurationSeconds(baseElapsedSeconds + delta);
        setText("fact-elapsed", text("runElapsed")(spoken(liveStr)));
      }
      const stageList = $("provision-stages");
      if (stageList) {
        const liveDurs = stageList.querySelectorAll(".stage-dur[data-started-at]");
        for (const dEl of liveDurs) {
          const iso = dEl.dataset.startedAt;
          if (!iso) continue;
          const nextDur = spoken(formatElapsedBetween(iso, null));
          if (nextDur && dEl.textContent !== nextDur) {
            dEl.textContent = nextDur;
          }
        }
      }
      updateEstimates();
    }
  }
  // "1m 42s" is read as "1분 42초" in Korean.
  const spoken = time => locale === "ko" ? String(time || "").replace("h", "시간").replace("m", "분").replace("s", "초") : String(time || "");
  // One element serves several screens, so it moves to the one that is open.
  function place(id, slot) {
    if ($(id).parentElement !== $(slot)) $(slot).append($(id));
  }
  const networkTestRunning = () => status?.network_test?.job?.status === "running";
  // The Hub offers the test after a failed installation when a blocked address can explain the failure.
  const networkAfterFailure = () => status?.network_test?.after_failure === true && runKind() === "failed";
  // The console sits next to the stages, or inside the network test card while that test runs.
  function placeLiveConsole() {
    const box = $("live-console");
    if (!box) return;
    const phase = status?.phase;
    const inTest = networkTestRunning();
    box.hidden = !inTest && (!(phase === "working" || (status?.execution && runKind())) || $("stages-section").hidden);
    const home = $(inTest ? "network-log-slot" : "run-board");
    if (box.parentElement !== home) {
      home.append(box);
      $("live-console-body").scrollTop = $("live-console-body").scrollHeight;
    }
    renderLiveTail();
  }
  function renderFirewallWait() {
    const wait = status?.phase === "working" ? firewallWait(hubLogs) : null;
    $("run-wait").hidden = !wait;
    if (!wait) return;
    setText("run-wait-title", text("runWaitTitle"));
    setText("run-wait-text", text("runWaitText")(wait.hosts.join(", "), wait.range, wait.hop, wait.left));
  }
  function renderLiveTail() {
    renderFirewallWait();
    const box = $("live-console");
    if (!box || box.hidden) return;
    const inTest = networkTestRunning();
    const live = connected && (inTest || status?.phase === "working" || status?.execution?.status === "still_running");
    box.dataset.live = String(live);
    setText("live-console-state", text(live ? "liveLogOn" : "liveLogOff"));
    $("live-console-tail").hidden = !live;
    const newest = hubLogs[hubLogs.length - 1];
    const ago = live && newest ? formatElapsedBetween(newest.timestamp, null) : "";
    setText("live-console-age", ago ? text("liveLogLast")(spoken(ago)) : "");
    if (!live) return;
    let title = "", since = "";
    if (inTest) {
      const active = networkTestSteps(status.network_test.progress).find(step => step.state === "active");
      title = text("networkTestStep")[active?.id] || active?.id || "";
      since = status.network_test.job.started_at;
    } else {
      const prog = resolveStageProgress();
      const stage = prog.catalog[Math.max(0, prog.currentIdx)];
      title = (locale === "ko" ? stage?.koTitle : stage?.enTitle) || "";
      since = prog.timings?.[prog.currentIdx]?.live_started_at || status?.execution?.started_at;
    }
    const elapsed = formatElapsedBetween(since, null);
    setText("live-console-now", `${title}${elapsed ? ` · ${spoken(elapsed)}` : ""}`);
    if (inTest) return;
    // A warning says what went wrong, not what is running now. The log below shows it.
    const step = hubLogs.findLast(entry => !["warn", "error"].includes(entry.level))?.message || title;
    setText("run-line-text", step.length > 160 ? `${step.slice(0, 159).trimEnd()}…` : step);
  }
  function syncLiveTicker() {
    const shouldRun = !destroyed && connected && (status?.phase === "working" || status?.execution?.status === "still_running" || status?.phase === "review" || networkTestRunning()) && !isDocumentHidden();
    if (shouldRun && !liveTickerTimer) {
      liveTickerTimer = setInterval(updateLiveIndicators, 1000);
    } else if (!shouldRun && liveTickerTimer) {
      clearInterval(liveTickerTimer);
      liveTickerTimer = null;
    }
    updateLiveIndicators();
  }
  const text = key => (locale === "ko" && ko[key]) || en[key] || en.requestFailed;
  const koMessages = {
    "Bootstrap execution cancelled by operator.": "설치 실행을 취소했습니다.",
    "Bootstrap setup reset. Select your runtime and database placement to begin.": "설정을 초기화했습니다. Azure에 연결한 뒤 런타임과 데이터베이스를 선택하세요.",
    "Retained setup session resumed. Review the active target and choose Deploy to generate a fresh plan.": "저장된 설정을 다시 불러왔습니다. 설치 대상을 확인하고 새 배포 계획을 만드세요.",
    "Deployment finished without an independently verified HTTPS Console URL. Inspect retained state before opening Console.": "배포는 끝났지만 Console의 HTTPS 주소를 확인하지 못했습니다. Console을 열기 전에 저장된 상태를 점검하세요.",
    "Signing in with Azure VM Managed Identity...": "Azure VM 관리 ID로 로그인하는 중입니다...",
    "Signed in with VM Managed Identity. Review the active subscription and choose AKS or ACA.": "VM 관리 ID로 로그인했습니다. 현재 구독을 확인하고 AKS 또는 ACA를 선택하세요.",
    "Managed Identity sign-in succeeded, but no enabled Azure subscription is assigned to this identity. Grant at least Contributor on the target RG or subscription.": "관리 ID로 로그인했지만 사용할 수 있는 Azure 구독이 없습니다. 대상 리소스 그룹이나 구독에 기여자(Contributor) 이상의 역할을 부여하세요.",
    "The deployment script left running by the previous Lifecycle Hub instance has exited. Resume from the retained stage checkpoint below.": "이전 Lifecycle Hub가 실행하던 배포 스크립트가 끝났습니다. 아래에서 멈춘 단계부터 다시 시작하세요.",
    "No active Azure CLI subscription detected locally. Run `az login` and refresh.": "이 컴퓨터에서 사용 중인 Azure CLI 구독을 찾지 못했습니다. `az login`을 실행한 뒤 새로 고치세요.",
    "Synced active Azure subscription with Lifecycle Hub session.": "현재 Azure 구독을 Lifecycle Hub에 반영했습니다.",
    "Signed in, but no enabled Azure subscription was returned. Refresh after selecting a subscription.": "로그인했지만 사용할 수 있는 Azure 구독이 없습니다. 구독을 선택한 뒤 새로 고치세요.",
    "Lifecycle Hub restarted while deployment was in progress. Resume from the retained stage checkpoint below.": "배포 중에 Lifecycle Hub가 다시 시작되었습니다. 아래에서 멈춘 단계부터 다시 시작하세요.",
    "Select runtime (AKS or ACA) and same-region PostgreSQL placement (Managed or Self-hosted) to review an exact deployment plan.": "런타임(AKS 또는 ACA)과 동일 리전 PostgreSQL 배치(관리형 또는 자체 호스팅)를 선택하면 정확한 배포 계획을 검토할 수 있습니다.",
    "Lifecycle Hub local bootstrap session initialized.": "Lifecycle Hub 로컬 부트스트랩 세션을 초기화했습니다.",
    "Sign in to Azure to begin first installation.": "1단계에서 'Azure 로그인' 또는 '구독 목록 조회'를 눌러 시작하세요.",
    "Signed in. Review the active subscription and choose AKS or ACA.": "Azure 연결이 완료되었습니다. 현재 구독을 검토하고 AKS 또는 ACA를 선택하세요.",
    "The network is ready and every required channel works. You can start the installation.": "네트워크가 준비되었고 필요한 모든 채널이 동작합니다. 설치를 시작할 수 있습니다.",
    "The network reaches every required address. You can resume the installation.": "필요한 주소에 모두 접속됩니다. 설치를 다시 시작할 수 있습니다.",
    "The network is ready, but the test could not prove every channel.": "네트워크는 준비되었지만 일부 채널은 테스트로 검증하지 못했습니다.",
    "The network test failed. Fix the failed checks and run the test again.": "네트워크 테스트에 실패했습니다. 실패한 항목을 해결한 뒤 다시 테스트하세요.",
    "Active Azure subscription refreshed.": "현재 Azure 기본 구독을 새로 고쳤습니다.",
    "Request queued for the local customer executor.": "요청을 로컬 실행기에 전달했습니다. 사전 점검 및 계획 생성을 준비하고 있습니다...",
    "Decision submitted to the exact checkpoint.": "승인 결정을 전달했습니다. 승인된 단계를 실행하고 있습니다...",
    "Review this exact checkpoint before continuing.": "계획 생성이 완료되었습니다. 아래 '실제 계획 검토' 카드에서 확인 후 승인하세요.",
    "Setup configuration reset. Review the active target and choose AKS or ACA.": "설정이 초기화되었습니다. 현재 대상을 검토하고 AKS 또는 ACA를 선택하세요.",
    "No first-install configuration has been retained.": "저장된 설치 구성이 없습니다. 현재 구독을 검토하고 런타임을 선택해 시작하세요.",
    "Retained installation exists. Explicitly resume to refresh plans and health.": "저장된 설치 구성이 있습니다. 이어서 진행하거나 설정을 초기화하세요.",
    "Retained installation preserved. Resume to refresh its exact target, plans and health.": "저장된 설치 구성이 있습니다. 이어서 진행하거나 설정을 초기화하세요.",
    "Executor stopped. Inspect private traces and retained evidence before resuming.": "실행기가 중단되었습니다. 상태를 점검한 뒤 재개하거나 '설정 초기화'로 다시 시작하세요.",
    "Independent health and zero-change acceptance completed.": "독립 상태 점검 및 Terraform 무변경 검증이 모두 완료되었습니다. 아래 '콘솔 열기' 버튼을 눌러 배포된 FDAI 웹 콘솔에 접속하세요.",
    "Installation is not accepted. Inspect retained private evidence before resuming.": "설치 준비 완료를 검증하지 못했습니다. 저장된 상태를 점검한 뒤 명시적으로 재개하세요. 대상 또는 리전을 바꾸려면 설정을 초기화하고 Bootstrap을 검토된 시작 옵션으로 다시 실행하세요.",
  };
  const koStageDetails = {
    "Preparing the clean source snapshot": "1/5 소스 체크아웃 스냅샷 검증 및 준비 중",
    "Verifying source and tenant-local identity names": "2/5 테넌트 내 Entra ID 표시 이름 중복 검사 중",
    "Checking AKS SKU, quota, and PostgreSQL availability": "3/5 선택한 리전의 AKS VM SKU, 쿼터 및 PostgreSQL 가용성 점검 중",
    "Checking the public compute estimate": "4/5 리전 컴퓨트 예상 비용 산정 중",
    "Preparing the checksum-pinned Terraform executable": "5/5 해시 검증된 Terraform 실행 파일 준비 중",
    "Preparing Foundation inputs and the retained execution context": "Foundation 입력 및 Terraform 계획 컨텍스트 준비 중",
    "Verifying the handoff and preparing the source snapshot for Bastion transfer": "[13/15] 애플리케이션 및 Entra 계획 (12 단계 완료) · Bastion을 통한 배포 스냅샷 전송 준비 중",
    "Verifying the handoff and preparing the signed kit for Bastion transfer": "[13/15] 애플리케이션 및 Entra 계획 (12 단계 완료) · Bastion을 통한 서명 키트 전송 준비 중",
    "Converging the focused private data-plane access path": "[14/15] 애플리케이션 및 런타임 배포 (13 단계 완료) · 프라이빗 데이터 플레인 접근 경로 구성 중",
    "Converging policy-forced private access before effect recovery": "[14/15] 애플리케이션 및 런타임 배포 (13 단계 완료) · 테넌트 정책에 따른 프라이빗 엔드포인트 연결 구성 중",
    "Recovering the failed infrastructure apply without repeating its effect": "[14/15] 애플리케이션 및 런타임 배포 (13 단계 완료) · 프라이빗 엔드포인트 구성 후 인프라 상태 검증 중",
    "Recovering by verification, or planning private infrastructure": "[14/15] 애플리케이션 및 런타임 배포 (13 단계 완료) · 프라이빗 인프라(PostgreSQL·ACR·Key Vault) 계획 수립 중",
    "Applying the approved infrastructure plan and verifying its effects": "[14/15] 애플리케이션 및 런타임 배포 (13 단계 완료) · 프라이빗 인프라(PostgreSQL·ACR·Key Vault) 생성 및 검증 중",
    "Preparing and planning the private AKS runtime": "[14/15] 애플리케이션 및 런타임 배포 (13 단계 완료) · 프라이빗 AKS 런타임 클러스터 계획 수립 중",
    "Planning Container Insights association after AKS cluster creation": "[14/15] 애플리케이션 및 런타임 배포 (13 단계 완료) · AKS 클러스터 생성 완료 후 Container Insights 연결 중",
    "Importing runtime images and reading back their digests": "[14/15] 애플리케이션 및 런타임 배포 (13 단계 완료) · 컨테이너 런타임 이미지 빌드 및 ACR 가져오기 중",
    "No capability token; the keyless Trial opens after the application deploys": "[14/15] 애플리케이션 및 런타임 배포 (13 단계 완료) · 30일 평가판(Trial) 라이선스 모드 준비 중",
    "Running database migrations and materializing catalogs": "[14/15] 애플리케이션 및 런타임 배포 (13 단계 완료) · 데이터베이스 스키마 마이그레이션 및 카탈로그 적재 중",
    "Recovering by verification, or planning the application": "[14/15] 애플리케이션 및 런타임 배포 (13 단계 완료) · AKS 애플리케이션 워크로드 배포 계획 수립 중",
    "Applying the approved application plan and verifying its effects": "[14/15] 애플리케이션 및 런타임 배포 (13 단계 완료) · AKS 애플리케이션 및 콘솔 서비스 배포 및 검증 중",
    "Opening the Trial window at the installation's anchored creation time": "[15/15] 최종 상태 및 무변경 검증 (14 단계 완료) · 30일 평가판(Trial) 활성화 중",
    "Collecting and independently reading back the initial inventory": "[15/15] 최종 상태 및 무변경 검증 (14 단계 완료) · 초기 리소스 인벤토리 수집 및 검증 중",
    "Publishing or explicitly skipping the frozen catalog review": "[15/15] 최종 상태 및 무변경 검증 (14 단계 완료) · 카탈로그 검토 체크포인트 확인 중",
    "Checking service health and a second zero-change Terraform plan": "[15/15] 최종 상태 및 무변경 검증 (14 단계 완료) · 서비스 상태 응답 및 2차 Terraform 무변경 검증 중",
    "Registering the Console redirect and publishing verified static files": "[15/15] 최종 상태 및 무변경 검증 (14 단계 완료) · 콘솔 Entra 리디렉션 등록 및 정적 웹 앱 게시 중",
  };
  function formatRuntimeShort(rt) {
    return rt === "container-apps" ? "ACA" : "AKS";
  }
  function formatDbShort(db, loc = locale) {
    if (db === "postgres-aca") return loc === "ko" ? "자체 호스팅 PG (ACA)" : "Self-hosted PG (ACA)";
    if (db === "postgres-aks") return loc === "ko" ? "자체 호스팅 PG (AKS)" : "Self-hosted PG (AKS)";
    return loc === "ko" ? "Managed PostgreSQL Flexible Server" : "Managed PostgreSQL Flex";
  }
  function formatEditionShort(ed, loc = locale) {
    const map = {
      "lite-observe-alert": loc === "ko" ? "경량(Lite) · 관측·알림 (무료)" : "Lite · Observe & Alert (Free)",
      "standard-sre": loc === "ko" ? "표준 SRE" : "Standard SRE",
      "full-enterprise": loc === "ko" ? "풀 엔터프라이즈" : "Full Enterprise",
      "role-sre-agent": loc === "ko" ? "역할: SRE 에이전트" : "Role: SRE Agent",
      "role-change-management": loc === "ko" ? "역할: 변경 관리" : "Role: Change Management",
      "role-security-watch": loc === "ko" ? "역할: 보안 감시" : "Role: Security Watch",
      "role-finops-cost": loc === "ko" ? "역할: FinOps · 비용" : "Role: FinOps & Cost",
    };
    return map[ed] || ed || "lite-observe-alert";
  }
  function localizeReviewTitle(title) {
    if (!title || locale !== "ko") return title || "";
    const m = title.match(/^Deploy FDAI Console \(([^/\s]+)\s*\/\s*([^)]+)\)$/);
    if (m) return `FDAI Console 배포 계획 (${formatRuntimeShort(m[1])} · ${formatDbShort(m[2], "ko")})`;
    return title;
  }
  function localizeReviewDetail(detail) {
    if (!detail || locale !== "ko") return detail || "";
    if (detail.startsWith("Subscription: ")) return `Azure 구독: ${detail.slice(14)}`;
    if (detail.startsWith("Resource group: ")) {
      const rest = detail.slice(16)
        .replace("(custom name; created automatically if absent)", "(사용자 지정 · 없으면 자동 생성)")
        .replace("(auto-created if absent)", "(기본 자동 생성 · 없으면 자동 생성)");
      return `설치 리소스 그룹: ${rest}`;
    }
    const rtMatch = detail.match(/^Runtime:\s*([^\s]+)\s*\(same-region co-located in ([^)]+)\)$/);
    if (rtMatch) return `배포 런타임: ${formatRuntimeShort(rtMatch[1])} (${rtMatch[2]} 동일 리전 배치)`;
    if (detail.startsWith("Database: Managed Azure PostgreSQL Flexible Server")) {
      const locM = detail.match(/co-located in ([^)]+)\)/);
      return `데이터베이스: 관리형 Azure PostgreSQL Flexible Server (PG 16, SSL${locM ? `, ${locM[1]} 동일 리전` : ""})`;
    }
    if (detail.startsWith("Database: Self-hosted ACA internal TCP container")) {
      const locM = detail.match(/same region ([^)]+)\)/);
      return `데이터베이스: 자체 호스팅 ACA 내부 TCP 컨테이너 ca-fdai-postgres:5432 (pgvector PG 16${locM ? `, ${locM[1]} 동일 리전` : ""})`;
    }
    if (detail.startsWith("Database: Self-hosted AKS StatefulSet")) {
      const locM = detail.match(/same region ([^)]+)\)/);
      return `데이터베이스: 자체 호스팅 AKS StatefulSet (32 GiB Managed Disk PVC${locM ? `, ${locM[1]} 동일 리전` : ""})`;
    }
    if (detail.startsWith("Deployment mode: ")) {
      const modeVal = detail.slice(17).trim();
      return `배포 모드: ${modeVal === "production" ? "운영(production)" : modeVal === "test" ? "테스트(test)" : modeVal}`;
    }
    if (detail.startsWith("Artifact origin: ")) {
      return `아티팩트 출처: ${detail.slice(17).replace("global Release Hub", "공식 Release Hub")}`;
    }
    const udrPath = detail.match(/^Outbound path: route to (\S+) through hub VNet (\S+) in subscription (\S+); no public IP is created$/);
    if (udrPath) return `아웃바운드 경로: 구독 ${udrPath[3]}의 허브 VNet ${udrPath[2]}에 있는 ${udrPath[1]} 경유 (공인 IP 없음)`;
    const natPath = detail.match(/^Outbound path: NAT gateway in the FDAI resource group; one egress public IP is created(?:; peered with hub VNet (\S+) in subscription (\S+))?$/);
    if (natPath) return `아웃바운드 경로: FDAI 리소스 그룹의 NAT 게이트웨이 (아웃바운드 공인 IP 1개 생성)${natPath[1] ? `, 구독 ${natPath[2]}의 허브 VNet ${natPath[1]}과 피어링` : ""}`;
    if (detail.startsWith("Outbound path: unchanged")) return "아웃바운드 경로: 기존 설치 구성 유지";
    const readAccess = detail.match(/^Read access: (.+) \(read roles only; the observed scope is chosen in Console Settings\)$/);
    if (readAccess) {
      const scope = readAccess[1].replace(/^root management group$/, "루트 관리 그룹").replace(/^installation subscription$/, "설치 구독")
        .replace(/^(\d+) selected subscription\(s\), (\d+) selected resource group\(s\)$/, "선택한 구독 전체 $1개, 리소스 그룹 $2개")
        .replace(/^FDAI resource group$/, "FDAI 리소스 그룹").replace(/^management group /, "관리 그룹 ").replace(/^resource groups /, "리소스 그룹 ");
      return `읽기 권한 범위: ${scope} (읽기 역할만 부여, 관측할 대상은 콘솔 설정에서 선택)`;
    }
    if (detail.startsWith("Equivalent CLI: ")) return `동등 CLI 명령: ${detail.slice(16)}`;
    const network = detail.match(/^Network \(VNet\): (.+) · (.+)$/);
    if (network) return `네트워크(VNet): ${network[1].replace(/^auto-generated$/, "자동 생성")} · ${network[2].replace(/^auto-select free \/24$/, "빈 /24 자동 선택")}`;
    const isolation = detail.match(/^Network isolation: (\S+) \((.+)\)$/);
    if (isolation) {
      const words = [
        ["default compatibility profile", "기본 프로필"],
        ["All backend Private Endpoints", "모든 백엔드 Private Endpoint"],
        ["PostgreSQL Flexible Server PE (VNet migration job, no public firewall)", "PostgreSQL Flexible Server PE(VNet 안에서 마이그레이션, 공개 방화벽 없음)"],
        ["Storage Files PE (publicNetworkAccess Disabled)", "Storage Files PE(공개 접근 차단)"],
        ["Console internal only + Entra sign-in; VPN or a connected network required", "콘솔은 내부 전용, Entra 로그인; VPN 또는 연결된 네트워크 필요"],
        ["existing Console HTTPS ingress kept + Entra Easy Auth", "기존 콘솔 HTTPS 진입점 유지, Entra 로그인"],
        ["ACA internal-only environment + Private DNS", "ACA 내부 전용 환경 + Private DNS"],
        ["AKS private cluster + internal LoadBalancer/ClusterIP", "AKS 프라이빗 클러스터 + 내부 LoadBalancer/ClusterIP"],
        ["VPN/Bastion/VNet access required", "VPN, Bastion 또는 VNet 접속 필요"],
      ];
      return `네트워크 격리: ${isolation[1]} (${words.reduce((all, [en, ko]) => all.replace(en, ko), isolation[2])})`;
    }
    const dnsReuse = detail.match(/^Private DNS: reuse existing Private DNS Zones in resource group (.+)$/);
    if (dnsReuse) return `Private DNS: 리소스 그룹 ${dnsReuse[1]}의 기존 Private DNS 영역 사용`;
    if (detail.startsWith("Private DNS: auto-create ")) return "Private DNS: 설치 리소스 그룹에 Private DNS 영역과 VNet 링크 자동 생성";
    if (detail.startsWith("Console ingress CIDR allowlist: ")) return `콘솔 접속 허용 CIDR: ${detail.slice(32)}`;
    if (detail === "AI model: use an existing Azure OpenAI account only") return "AI 모델: 기존 Azure OpenAI 계정만 사용";
    if (detail.startsWith("AI model: use an existing Azure OpenAI account, otherwise create one")) {
      return "AI 모델: 기존 Azure OpenAI 계정을 사용하고, 없으면 계정과 채팅 모델을 새로 만듦 (토큰 사용량만큼 과금, 요청은 설치 리전 밖의 Azure에서 처리될 수 있음)";
    }
    if (detail.startsWith("Release version: ")) return `FDAI 버전: ${detail.slice(17)}`;
    if (detail.startsWith("Azure resource tags: ")) return `Azure 리소스 태그: ${detail.slice(21)}`;
    if (detail.startsWith("Azure Policy-derived deploy options: ")) {
      return `Azure Policy 기반 배포 옵션: ${detail.slice("Azure Policy-derived deploy options: ".length)}`;
    }
    return detail;
  }
  function localizeMessage(value) {
    if (!value || locale !== "ko") return value;
    if (koMessages[value]) return koMessages[value];
    // The handoff check is also the status message, and the Hub sends its Korean text with it.
    const handoff = status?.handoff_verification;
    if (handoff?.summary_ko && value === handoff.summary) return handoff.summary_ko;
    const accessNote = ` ${PRIVATE_ACCESS_MARK}`;
    if (value.includes(accessNote)) {
      return `${localizeMessage(value.slice(0, value.indexOf(accessNote)))} 공인 주소가 없으므로, 이 VNet에 연결되고 프라이빗 DNS 영역을 조회할 수 있는 사내망에서 접속하세요.`;
    }
    const networkRun = value.match(/^Preparing and testing the network in (.+) \((job-[0-9a-f]+)\)\.$/);
    if (networkRun) return `리소스 그룹 ${networkRun[1]}에서 네트워크를 준비하고 테스트하는 중입니다 (${networkRun[2]}).`;
    const orphanStop = value.match(/^Stopping the orphaned deploy script \(process group (\d+)\)\. Wait about (\d+)s, then Resume\.$/);
    if (orphanStop) return `남아 있던 배포 스크립트를 중지하는 중입니다 (프로세스 그룹 ${orphanStop[1]}). 약 ${orphanStop[2]}초 뒤에 다시 시작하세요.`;
    const orphanRun = value.match(/^The deploy script started before this Lifecycle Hub restart is still running \(process group (\d+)\)\./);
    if (orphanRun) return `Lifecycle Hub가 다시 시작되기 전에 실행한 배포 스크립트가 아직 돌고 있습니다 (프로세스 그룹 ${orphanRun[1]}). 끝날 때까지 기다리거나 중지한 뒤 다시 시작하세요.`;
    const resumeRun = value.match(/^Resuming retained Azure deployment \((\S+) \+ (\S+) in (\S+) \/ (.+), (job-[0-9a-f]+)\)\./);
    if (resumeRun) return `멈춘 Azure 배포를 이어서 실행합니다 (${formatRuntimeShort(resumeRun[1])} · ${formatDbShort(resumeRun[2], "ko")} · 리전 ${resumeRun[3]} · 리소스 그룹 ${resumeRun[4]}, ${resumeRun[5]}).`;
    if (value.startsWith("Network test stopped.")) {
      return "네트워크 테스트를 중지했습니다. 이미 만든 네트워크는 남아 있으며, 리소스 그룹에 ci-fdai-probe-* 임시 컨테이너가 남아 있을 수 있습니다. 마무리하려면 다시 테스트하세요.";
    }
    if (value.startsWith("Select runtime (AKS or ACA)")) {
      return "런타임(ACA 또는 AKS), 데이터베이스, 설치 리소스 그룹을 선택한 뒤 배포 계획을 검토하세요.";
    }
    if (value === "Deployment plan declined. No Azure changes were applied.") {
      return "배포 계획 검토를 취소하고 이전 단계로 돌아왔습니다. Azure 리소스는 변경되지 않았습니다.";
    }
    if (value.startsWith("Bootstrap execution aborted by operator confirmation.")) {
      return "운영자 확인으로 설치 실행이 중단되었습니다. 보존된 상태와 롤백 체크리스트를 점검한 뒤 계속 진행하세요.";
    }
    if (value.startsWith("Starting Azure CLI device-code sign-in.")) {
      return "Azure CLI 디바이스 코드 로그인을 시작합니다. 브라우저에서 안내된 코드를 입력해 인증을 완료하세요.";
    }
    if (value.startsWith("Opening Azure CLI sign-in on this workstation")) {
      return "이 PC에서 Azure CLI 로그인 창을 여는 중입니다...";
    }
    if (value === "Failed to stage uploaded Stencil profile JSON.") {
      return "업로드한 Stencil 프로필 JSON을 준비하는 데 실패했습니다. 파일 형식을 확인해 주세요.";
    }
    const updatedProfileMatch = value.match(/^Updated guided profile:\s*([^\s]+)\s*\+\s*([^\s]+)\s*\(([^)]+)\)\s*in\s*([^.]+)\.$/);
    if (updatedProfileMatch) {
      return `설치 대상 구성을 업데이트했습니다 (${formatRuntimeShort(updatedProfileMatch[1])} · ${formatDbShort(updatedProfileMatch[2], "ko")} · ${updatedProfileMatch[4]}).`;
    }
    const reviewRgMatch = value.match(/^Review the exact same-region deployment plan \(([^+\s]+)\s*\+\s*([^\s]+)\s+in\s+([^/\s]+)\s*\/\s*([^)]+)\)\s+before approval\.$/);
    if (reviewRgMatch) {
      return `승인 전에 배포 계획(${formatRuntimeShort(reviewRgMatch[1])} · ${formatDbShort(reviewRgMatch[2], "ko")} · 리전 ${reviewRgMatch[3]} · 리소스 그룹 ${reviewRgMatch[4]})을 검토하세요.`;
    }
    const reviewMatch = value.match(/^Review the exact same-region deployment plan \(([^+\s]+)\s*\+\s*([^\s]+)\s+in\s+([^)]+)\)\s+before approval\.$/);
    if (reviewMatch) {
      return `승인 전에 동일 리전 배포 계획(${formatRuntimeShort(reviewMatch[1])} · ${formatDbShort(reviewMatch[2], "ko")} · 리전 ${reviewMatch[3]})을 검토하세요.`;
    }
    const approvedDryMatch = value.match(/^Approved exact plan \(([^)]+)\)\. Running bounded dry-run preflight \(([^)]+)\)\.$/);
    if (approvedDryMatch) return `계획이 승인되었습니다 (${approvedDryMatch[1]}). 드라이런 사전 검증을 실행 중입니다 (${approvedDryMatch[2]}).`;
    const approvedLiveMatch = value.match(/^Approved exact plan \(([^)]+)\)\. Executing Azure deployment \(([^)]+)\)\.$/);
    if (approvedLiveMatch) return `계획이 승인되었습니다 (${approvedLiveMatch[1]}). Azure 배포를 실행 중입니다 (${approvedLiveMatch[2]}).`;
    const readyMatch = value.match(/^Deployment verified ready \(([^)]+)\)\.$/);
    if (readyMatch) return `Azure 배포 및 상태 검증이 완료되었습니다 (${readyMatch[1]}).`;
    const dryRunMatch = value.match(/^Dry-run plan verified \(([^)]+)\)\. No Azure resources were modified\./);
    if (dryRunMatch) return `드라이런 배포 계획 검증이 완료되었습니다 (${dryRunMatch[1]}). 실제 Azure 리소스는 변경되지 않았습니다.`;
    const pfBlocked = value.match(/^Azure region '([^']+)' preflight blocked \((.+)\)\./);
    if (pfBlocked) return `선택한 '${pfBlocked[1]}' 리전에서 사전 점검이 차단되었습니다 (사유: ${pfBlocked[2]}). 설정을 초기화하고 Bootstrap을 중지한 다음, 가용한 리전을 검토해 --region 옵션으로 다시 시작하세요.`;
    const groups = value.match(/^Existing FDAI resource groups \((.+)\) already exist in region '([^']+)'/);
    if (groups) return `선택한 '${groups[2]}' 지역에 이미 FDAI 리소스 그룹(${groups[1]})이 존재합니다. 설정을 초기화하고 Bootstrap을 중지한 다음, 다른 리전을 검토해 --region 옵션으로 다시 시작하세요.`;
    const occupied = value.match(/^Existing FDAI resource groups already occupy region '([^']+)'/);
    if (occupied) return `선택한 '${occupied[1]}' 지역에서 사용할 수 있는 FDAI 워크로드 이름을 찾지 못했습니다. 사용하지 않는 테스트 리소스 그룹을 정리하거나, 설정을 초기화하고 Bootstrap을 다른 --region 옵션으로 다시 시작하세요.`;
    const stopped = value.match(/^Stage '([^']+)' stopped \(([^)]+)\)/);
    if (stopped) return `'${stopped[1]}' 단계에서 일시 중단되었습니다 (사유: ${stopped[2]}).`;
    for (const [enPrefix, koPrefix] of Object.entries(koStageDetails)) {
      if (value === enPrefix) return `${koPrefix}...`;
      if (value.startsWith(`${enPrefix} - elapsed `)) {
        return `${koPrefix}... (경과 ${value.split(" - elapsed ")[1]})`;
      }
    }
    const tfMatch = value.match(/^"[a-z0-9_]+":\s*\d+(?:\s*-\s*elapsed\s+([0-9:]+))?$/);
    if (tfMatch) {
      return `[14/15] 애플리케이션 및 런타임 배포 (13 단계 완료) · 승인된 Terraform 리소스 변경 적용 중...${tfMatch[1] ? ` (경과 ${tfMatch[1]})` : ""}`;
    }
    const dcMatch = value.match(/^Device code sign-in: open (https:\/\/[^\s]+) and enter code ([A-Z0-9]+) to authenticate\.$/);
    if (dcMatch) {
      return `디바이스 코드 로그인: 브라우저에서 ${dcMatch[1]} 를 열고 코드 [${dcMatch[2]}] 를 입력해 인증을 완료하세요.`;
    }
    const stageRun = value.match(/^\[(\d+\/\d+)\] (.+) \(([^()]+)\)$/);
    const koStage = (title) => [...CONSOLE_STAGE_CATALOG, ...LIFECYCLE_HUB_STAGE_CATALOG].find((stage) => stage.enTitle === title)?.koTitle || title;
    if (stageRun && koStage(stageRun[2]) !== stageRun[2]) return `[${stageRun[1]}] ${koStage(stageRun[2])} (${stageRun[3]})`;
    // The diagnosis card below this line shows the Korean remedy, so the sentence names only the stage and the cause.
    const failedRun = value.match(/^Bootstrap execution failed \(exit_code=(-?\d+)(?:, category=([^)\s]+))?(?: at stage '([^']+)')?\)([.:])/);
    if (failedRun) {
      const facts = [failedRun[3] && `단계 '${koStage(failedRun[3])}'`, failedRun[2] && `원인 ${failedRun[2]}`, `종료 코드 ${failedRun[1]}`].filter(Boolean).join(" · ");
      if (status?.execution?.dry_run === true) return `드라이런에서 고쳐야 할 문제를 찾았습니다 (${facts}). Azure는 변경되지 않았습니다. 아래 조치 안내를 확인하세요.`;
      return `설치가 실패했습니다 (${facts}). ${failedRun[4] === ":" ? "아래 조치 안내를 확인하세요." : "다시 시작하기 전에 실행 로그의 마지막 부분을 확인하세요."}`;
    }
    const handoffRun = value.match(/^Admin handoff required \(([^)\s]+)(?: at stage '([^']+)')?\):/);
    if (handoffRun) return `관리자 작업이 필요합니다 (${handoffRun[2] ? `단계 '${koStage(handoffRun[2])}' · ` : ""}원인 ${handoffRun[1]}). 아래 조치 안내를 확인하세요.`;
    if (value.startsWith("Dry-run detected an Azure Policy conflict (0 Azure changes):")) {
      return "드라이런에서 Azure Policy 충돌을 찾았습니다. Azure는 변경되지 않았습니다. 아래 조치 안내를 확인하세요.";
    }
    if (value.startsWith("[") && value.includes("] ")) {
      const koSubPhases = {
        "Application identity": "애플리케이션 Entra ID 구성",
        "Managed-host transfer": "관리형 실행기(Runner)로 배포 패키지 전송 중",
        "Private infrastructure": "프라이빗 인프라(PostgreSQL·ACR·Key Vault) 계획 및 배포 중",
        "AKS cluster and node pools": "AKS 클러스터 및 노드 풀 프로비저닝 중",
        "Runtime images": "컨테이너 런타임 이미지 빌드 및 ACR 가져오기 중",
        "Database placement": "데이터베이스 배치 구성 중",
        "Capability mode": "런타임 기능 및 라이선스 모드 설정 중",
        "Database and catalogs": "데이터베이스 마이그레이션 및 카탈로그 적재 중",
        "Application deployment": "AKS 워크로드 및 콘솔 서비스 배포 중",
        "Initial resource inventory": "초기 리소스 인벤토리 수집 및 검증 중",
        "Frozen catalog review": "카탈로그 검토 체크포인트 확인 중",
        "Health and zero-change plan": "서비스 상태 응답 및 Terraform 무변경 검증 중",
        "Cleanup and final receipt": "임시 전송 파일 정리 및 최종 영수증 기록 중",
      };
      let out = value.replace(" complete", " 단계 완료").replace("- elapsed ", "· 경과 ");
      const idxMatch = out.match(/^\[(\d{2})\/15\]\s+([^(]+)\((\d+\s*단계 완료)\)(.*)$/);
      if (idxMatch) {
        const stIdx = Number(idxMatch[1]) - 1;
        const stMeta = STAGE_CATALOG[stIdx];
        const koTitle = stMeta ? stMeta.koTitle : idxMatch[2].trim();
        let rest = idxMatch[4] || "";
        for (const [enSub, koSub] of Object.entries(koSubPhases)) {
          if (rest.includes(`- ${enSub}`)) rest = rest.replace(`- ${enSub}`, `· ${koSub}`);
        }
        return `[${idxMatch[1]}/15] ${koTitle} (${idxMatch[3]})${rest}`;
      }
      return out;
    }
    return value;
  }
  const CONSOLE_STAGE_CATALOG = [
    { id: "providers_rg", enTitle: "Providers & Resource Group", enDesc: "Verify CLI extensions, register required Azure providers, and ensure target resource group", koTitle: "리소스 공급자 및 리소스 그룹", koDesc: "Azure CLI 확장 확인, 필수 리소스 공급자(RP) 등록 및 대상 리소스 그룹 준비" },
    { id: "acr_images", enTitle: "ACR & Container Images", enDesc: "Ensure Azure Container Registry and import signed release images", koTitle: "ACR 및 컨테이너 이미지 준비", koDesc: "ACR 확인/생성 및 Release Hub 서명 릴리스 이미지 가져오기" },
    { id: "identities_rbac", enTitle: "Managed Identities & RBAC", enDesc: "Provision least-privilege UAMIs and verify required AcrPull/Reader RBAC assignments", koTitle: "관리 ID 및 RBAC 권한 부여", koDesc: "최소 권한 UAMI 생성 및 필수 AcrPull·Reader RBAC 역할 할당 검증" },
    { id: "database", enTitle: "Database Provisioning", enDesc: "Provision Managed PostgreSQL Flexible Server (self-hosted DB is wired in Network & Runtime)", koTitle: "데이터베이스 프로비저닝", koDesc: "Managed PostgreSQL 생성 (자체 호스팅 선택 시 런타임 인프라 단계에서 구성)" },
    { id: "entra_app", enTitle: "Entra ID Authentication", enDesc: "Create or reuse Entra ID Easy Auth v2 app registration and App Roles", koTitle: "Entra ID 인증 앱 구성", koDesc: "Entra ID Easy Auth v2 앱 등록/재사용 및 App Role 준비" },
    { id: "runtime_infra", enTitle: "Network & Runtime Infrastructure", enDesc: "Provision VNet, Private Endpoints, Storage/NFS, ACA Environment or AKS Cluster", koTitle: "네트워크 및 런타임 인프라", koDesc: "VNet, Private Endpoint, 스토리지(NFS), ACA 환경 또는 AKS 클러스터 구성" },
    { id: "db_migrations", enTitle: "Database Schema Migrations", enDesc: "Apply ordered SQL migrations and verify database schema readiness", koTitle: "데이터베이스 마이그레이션", koDesc: "순차 SQL 마이그레이션 적용 및 데이터베이스 스키마 검증" },
    { id: "workloads_verify", enTitle: "Workloads & Readiness Verification", enDesc: "Deploy Core/Operator/Console apps, bind Easy Auth, and verify HTTPS readiness", koTitle: "워크로드 배포 및 정상 동작 검증", koDesc: "Core/Operator/Console 배포, Easy Auth 연동 및 HTTPS 정상 응답 검증" },
  ];
  const LIFECYCLE_HUB_STAGE_CATALOG = [
    { id: "providers_rg", enTitle: "Resource Group", enDesc: "Verify CLI extensions and ensure target Azure resource group", koTitle: "리소스 그룹 준비", koDesc: "Azure CLI 확장 확인 및 대상 리소스 그룹 준비" },
    { id: "acr_images", enTitle: "Hub Container Image", enDesc: "Resolve or build fdai-lifecycle-hub image in ACR", koTitle: "Hub 컨테이너 이미지 준비", koDesc: "ACR에서 fdai-lifecycle-hub 이미지 준비" },
    { id: "runtime_infra", enTitle: "ACA Environment & Log Analytics", enDesc: "Ensure Log Analytics workspace and Container Apps environment", koTitle: "ACA 환경 및 Log Analytics", koDesc: "Log Analytics 및 Container Apps 환경 구성" },
    { id: "database", enTitle: "Durable State Storage", enDesc: "Configure Azure Files share or Managed PostgreSQL Flexible Server", koTitle: "영구 상태 저장소 구성", koDesc: "Azure Files 공유 또는 Managed PostgreSQL 구성" },
    { id: "workloads_verify", enTitle: "Deploy Lifecycle Hub App", enDesc: "Deploy or update fdai-hub Container App and lock HTTPS origin", koTitle: "Lifecycle Hub 앱 배포", koDesc: "fdai-hub Container App 배포 및 HTTPS 오리진 고정" },
    { id: "verify", enTitle: "Readiness Verification", enDesc: "Verify HTTPS /healthz readiness and Phase 2 Entra handoff", koTitle: "정상 동작 검증", koDesc: "HTTPS /healthz 정상 응답 확인 및 Phase 2 핸드오프 생성" },
  ];
  const STAGE_CATALOG = CONSOLE_STAGE_CATALOG;
  const stageStateLabels = {
    en: { completed: "Completed", skipped: "Skipped", repaired: "Repaired", active: "In progress", waiting: "Approval required", failed: "Failed", blocked: "Blocked", interrupted: "Interrupted", pending: "Pending" },
    ko: { completed: "완료", skipped: "건너뜀", repaired: "보정 완료", active: "진행 중", waiting: "승인 필요", failed: "실패", blocked: "차단됨", interrupted: "중단됨", pending: "대기 중" },
  };
  function getCanonicalStageCatalog() {
    const dynamicDefs = Array.isArray(status?.telemetry?.deploy_stages) ? status.telemetry.deploy_stages : [];
    if (dynamicDefs.length > 0) {
      return dynamicDefs.map(s => ({
        id: s.id,
        enTitle: s.title || s.id,
        koTitle: s.title_ko || s.title || s.id,
        enDesc: s.desc || "",
        koDesc: s.desc_ko || s.desc || "",
      }));
    }
    const target = status?.guided_profile?.install_target || getSelectedInstallTarget();
    return target === "lifecycle-hub" ? LIFECYCLE_HUB_STAGE_CATALOG : CONSOLE_STAGE_CATALOG;
  }
  // Seconds per stage, measured in one live console installation (2026-12-27: ACA, self-hosted
  // PostgreSQL, private backends with NAT). A stage that another choice changes has no estimate.
  const MEASURED_STAGE_SECONDS = {
    providers_rg: 14, acr_images: 106, identities_rbac: 102, database: 37,
    entra_app: 15, runtime_infra: 369, db_migrations: 258, workloads_verify: 193,
  };
  function stageEstimateSeconds(stageId, { target, runtime, database }) {
    if (target === "lifecycle-hub") return null;
    if (runtime === "aks" && ["runtime_infra", "db_migrations", "workloads_verify"].includes(stageId)) return null;
    if (database === "postgres-flex" && stageId === "database") return null;
    return MEASURED_STAGE_SECONDS[stageId] ?? null;
  }
  function runEstimateScope(source) {
    const profile = status?.guided_profile || {};
    const runtime = source?.runtime_platform || profile.runtime_platform || "container-apps";
    return {
      target: source?.install_target || profile.install_target || "console",
      runtime,
      database: source?.database_placement || profile.database_placement || (runtime === "aks" ? "postgres-flex" : "postgres-aca"),
    };
  }
  const roundMinutes = seconds => Math.round(seconds / 60);
  function formatTotalEstimate(source) {
    const scope = runEstimateScope(source);
    const stages = (scope.target === "lifecycle-hub" ? LIFECYCLE_HUB_STAGE_CATALOG : CONSOLE_STAGE_CATALOG)
      .map(stage => ({ stage, seconds: stageEstimateSeconds(stage.id, scope) }));
    const open = stages.filter(item => item.seconds === null);
    if (open.length === stages.length) return { value: "-", note: text("estNone") };
    const minutes = roundMinutes(stages.reduce((sum, item) => sum + (item.seconds || 0), 0));
    return open.length > 0
      ? { value: text("estAtLeast")(minutes), note: text("estOpen")(open.map(({ stage }) => locale === "ko" ? stage.koTitle : stage.enTitle).join(", ")) }
      : { value: text("estAbout")(minutes), note: text("estBasis") };
  }
  const secondsSince = iso => {
    const ms = Date.parse(iso || "");
    return Number.isFinite(ms) ? Math.max(0, (Date.now() - ms) / 1000) : 0;
  };
  // Time left of a live installation: the rest of the running stage, then every pending stage.
  function remainingEstimateText() {
    const exec = status?.execution;
    if (!connected || status?.phase !== "working" || !exec || exec.dry_run !== false) return "";
    const prog = resolveStageProgress();
    const scope = runEstimateScope(exec);
    let seconds = 0, known = 0, open = 0, over = false;
    prog.catalog.forEach((stage, idx) => {
      if (!["active", "waiting", "pending"].includes(prog.states[idx])) return;
      const estimate = stageEstimateSeconds(stage.id, scope);
      if (estimate === null) { open += 1; return; }
      known += 1;
      const spent = secondsSince(prog.timings?.[idx]?.live_started_at);
      if (spent > estimate) over = true;
      seconds += Math.max(0, estimate - spent);
    });
    if (known === 0) return "";
    if (over && seconds === 0) return open > 0 ? "" : text("estOver");
    const minutes = roundMinutes(seconds);
    return open > 0 ? (minutes < 1 ? "" : text("estLeftAtLeast")(minutes)) : text("estLeft")(minutes);
  }
  function updateEstimates() {
    setText("fact-remaining", remainingEstimateText());
    const running = $("provision-stages")?.querySelector(".stage-est[data-started-at]");
    if (!running) return;
    const over = secondsSince(running.dataset.startedAt) > Number(running.dataset.seconds);
    const about = text("estAbout")(roundMinutes(Number(running.dataset.seconds)));
    const next = over ? `/ ${about} · ${text("estOver")}` : `/ ${about}`;
    if (running.textContent !== next) running.textContent = next;
  }
  function resolveStageProgress() {
    const phase = status?.phase || "idle";
    const exec = status?.execution || null;
    const catalog = getCanonicalStageCatalog();
    const total = catalog.length;
    const execTimings = Array.isArray(exec?.stage_timings) ? exec.stage_timings : [];
    const isLiveRun = Boolean(
      exec && (
        phase === "working" ||
        ["failed", "blocked", "interrupted"].includes(phase) ||
        (phase === "ready" && status?.deployment_ready) ||
        (phase === "unverified" && exec.dry_run === false)
      )
    );
    if (isLiveRun) {
      const timingById = new Map(execTimings.map(t => [t.id, t]));
      const hasAnyReportedTiming = execTimings.some(t => t && t.status && t.status !== "pending");
      // A resumed run starts with an empty timing list. The stages that ended before still count.
      const doneBefore = new Set(Array.isArray(exec.completed_stages) ? exec.completed_stages : []);
      const states = catalog.map((st, idx) => {
        const t = timingById.get(st.id);
        if ((!t?.status || t.status === "pending") && doneBefore.has(st.id)) return "completed";
        if (t && typeof t.status === "string" && t.status) {
          if (phase === "ready" && status?.deployment_ready && t.status === "pending") return "completed";
          return t.status;
        }
        if (phase === "ready" && status?.deployment_ready) return "completed";
        if (!hasAnyReportedTiming && idx === 0) {
          if (phase === "failed") return "failed";
          if (phase === "blocked" || phase === "interrupted") return "blocked";
          if (phase === "working") return "active";
        }
        return "pending";
      });
      if (phase === "working" && !exec.failed_stage && !states.some(s => s === "active" || s === "waiting")) {
        let promoteIdx = exec.current_stage
          ? catalog.findIndex(s => s.id === exec.current_stage)
          : -1;
        if (promoteIdx < 0 || states[promoteIdx] !== "pending") {
          promoteIdx = states.findIndex(s => s === "pending");
        }
        if (promoteIdx >= 0) {
          states[promoteIdx] = "active";
        }
      }
      const timings = catalog.map((st, idx) => {
        const t = timingById.get(st.id);
        if (!t) return null;
        const stState = states[idx];
        const isLiveActive = (phase === "working" || exec.status === "still_running")
          && stState === "active"
          && !t.finished_at
          && Boolean(t.started_at);
        const dur = t.started_at
          ? formatElapsedBetween(t.started_at, t.finished_at || (isLiveActive ? null : t.started_at))
          : "";
        return {
          start_time: formatIsoHms(t.started_at),
          end_time: formatIsoHms(t.finished_at),
          duration: dur,
          live_started_at: isLiveActive ? t.started_at : "",
        };
      });
      let currentIdx = -1;
      if (exec.failed_stage) {
        currentIdx = catalog.findIndex(s => s.id === exec.failed_stage);
      } else if (exec.current_stage) {
        currentIdx = catalog.findIndex(s => s.id === exec.current_stage);
      }
      if (currentIdx < 0) {
        currentIdx = states.findIndex(s => s === "failed" || s === "blocked" || s === "active");
      }
      if (currentIdx < 0) {
        const lastDone = states.reduce((acc, s, i) => (s === "completed" || s === "skipped" || s === "repaired" ? i : acc), -1);
        currentIdx = phase === "ready" && status?.deployment_ready
          ? Math.max(0, total - 1)
          : Math.min(Math.max(0, total - 1), Math.max(0, lastDone + 1));
      }
      const completedCount = states.filter(s => s === "completed" || s === "skipped" || s === "repaired").length;
      const failedCount = states.filter(s => s === "failed" || s === "blocked").length;
      const activeCount = states.filter(s => s === "active" || s === "waiting").length;
      const queuedCount = Math.max(0, total - completedCount - failedCount - activeCount);
      const elapsed = exec.started_at ? formatElapsedBetween(exec.started_at, exec.finished_at) : "";
      return { catalog, timings, isDynamic: true, currentIdx, completedCount, activeCount, failedCount, queuedCount, elapsed, states };
    }

    if (phase === "ready" && status?.deployment_ready) {
      return {
        catalog,
        timings: null,
        isDynamic: true,
        currentIdx: Math.max(0, total - 1),
        completedCount: total,
        activeCount: 0,
        failedCount: 0,
        queuedCount: 0,
        elapsed: "",
        states: catalog.map(() => "completed"),
      };
    }
    const states = catalog.map(() => "pending");
    return {
      catalog,
      timings: null,
      isDynamic: true,
      currentIdx: -1,
      completedCount: 0,
      activeCount: 0,
      failedCount: 0,
      queuedCount: total,
      elapsed: "",
      states,
    };
  }
  const DEFAULT_RESOURCE_TAGS = "env=prd, service=fdai";
  let rgManuallyEdited = false;
  let tagsManuallyEdited = false;
  let lastEnvCode = "prd";
  let recoveryTagsManuallyEdited = false;
  let recoveryRegionManuallyEdited = false;
  let recoveryNetworkManuallyEdited = false;
  let lastRecoveryTagDiagKey = "";
  let lastRecoveryExtraDiagKey = "";
  let detectedPolicyRequiredTags = [];
  let rgInputFocused = false;
  let rgResetToAuto = false;
  let vnetManuallyEdited = false;
  let vnetInputFocused = false;
  let vnetCidrManuallyEdited = false;
  let vnetCidrInputFocused = false;
  let vnetResetToAuto = false;
  let targetNameDrafts = {};
  function isValidVnetName(raw) {
    const trimmed = String(raw || "").trim();
    if (!trimmed) return true;
    return /^[A-Za-z0-9]([A-Za-z0-9_.-]{0,62}[A-Za-z0-9])?$/.test(trimmed);
  }
  function formatVnetSummary(vnetName, vnetCidr) {
    const n = String(vnetName || "").trim() || text("vnetAutoName");
    const c = String(vnetCidr || "").trim() || text("vnetAutoCidr");
    return `${n} · ${c}`;
  }
  // The always-on Hub has names of its own, so it never takes over resources of FDAI.
  // The profile holds the names of its own target. These are the names of the selected one.
  function selectedTargetNames() {
    const profile = status?.guided_profile;
    if (!profile) return null;
    if (!profile.install_target || profile.install_target === getSelectedInstallTarget()) {
      return {
        resource_group: profile.resource_group_mode === "custom" && profile.resource_group_generated !== true ? profile.resource_group : "",
        vnet_name: profile.vnet_name_mode === "custom" ? profile.vnet_name : "",
        naming: profile.naming,
      };
    }
    return profile.other_target_names || null;
  }
  function computeDefaultVnetName(runtimeVal, regionVal) {
    const regShort = regionShortClient(regionVal);
    if (getSelectedInstallTarget() === "lifecycle-hub") return `vnet-fdai-hub-${regShort}`;
    const rtSlug = runtimeVal === "container-apps" ? "aca" : "aks";
    return `vnet-fdai-${rtSlug}-${regShort}`;
  }
  // A private network needs a range that fits the company network, so the fields stay open there.
  // Public access works with the defaults and shows them in one line.
  function syncVnetDisclosure() {
    const box = $("vnet-disclosure");
    if (!box) return;
    const invalid = Boolean(box.querySelector('[aria-invalid="true"]'));
    const wasPrivate = box.dataset.network === "private";
    const isPrivate = getSelectedNetworkMode() !== "public";
    if (isPrivate) box.open = true;
    else if (wasPrivate) box.open = invalid;
    else if (invalid && box.dataset.attention !== "true") box.open = true;
    box.dataset.network = isPrivate ? "private" : "public";
    box.dataset.attention = String(invalid);
    setText("vnet-summary-value", invalid ? text("optionalFieldsCheck") : formatVnetSummary($("vnet-name")?.value, $("vnet-cidr")?.value));
    $("vnet-summary-value").dataset.status = invalid ? "warn" : "";
  }
  // A VNet name that the Hub already holds. It must be sent again, because an empty name means the default.
  function serverCustomVnetName() {
    return vnetResetToAuto ? "" : String(selectedTargetNames()?.vnet_name || "").trim();
  }
  function submittedVnetName() {
    return vnetManuallyEdited ? ($("vnet-name")?.value || "").trim() : serverCustomVnetName();
  }
  function syncVnetFields(runtimeVal, regionVal, plannedVnetName) {
    const nameEl = $("vnet-name");
    const cidrEl = $("vnet-cidr");
    const errEl = $("vnet-error");
    const badge = $("vnet-mode-badge");
    const resetBtn = $("vnet-reset-btn");
    const profile = status?.guided_profile || {};
    const autoVnet = plannedVnetName || computeDefaultVnetName(runtimeVal, regionVal);
    if (status?.phase === "review" || status?.phase === "working") {
      vnetManuallyEdited = false;
      vnetCidrManuallyEdited = false;
    }
    if (!selectedTargetNames()?.vnet_name) {
      vnetResetToAuto = false;
    }
    if (nameEl) {
      nameEl.placeholder = autoVnet;
      if (!vnetManuallyEdited && !vnetInputFocused && document.activeElement !== nameEl) {
        nameEl.value = serverCustomVnetName() || autoVnet;
      }
    }
    if (cidrEl && !vnetCidrManuallyEdited && !vnetCidrInputFocused && document.activeElement !== cidrEl) {
      cidrEl.value = vnetResetToAuto ? "" : (profile.vnet_cidr || "");
    }
    const nameVal = nameEl ? nameEl.value.trim() : (profile.effective_vnet_name || autoVnet);
    const cidrVal = cidrEl ? cidrEl.value.trim() : (profile.vnet_cidr || "");
    const nameOk = isValidVnetName(nameVal);
    const cidrError = vnetCidrErrorText(cidrVal);
    const cidrOk = !cidrError;
    const aksPrivateTooSmall = runtimeVal === "aks" && getSelectedNetworkMode() !== "public" && cidrOk && Boolean(cidrVal) && Number(cidrVal.split("/")[1]) > 24;
    if (nameEl) nameEl.setAttribute("aria-invalid", nameOk ? "false" : "true");
    if (cidrEl) cidrEl.setAttribute("aria-invalid", (cidrOk && !aksPrivateTooSmall) ? "false" : "true");
    const isCustom = Boolean(((vnetManuallyEdited || serverCustomVnetName()) && nameVal && nameVal !== autoVnet) || cidrVal);
    if (badge) {
      badge.dataset.mode = isCustom ? "custom" : "auto";
      const key = isCustom ? "vnetModeCustom" : "vnetModeAuto";
      badge.dataset.i18n = key;
      badge.textContent = text(key);
    }
    if (resetBtn) resetBtn.hidden = !isCustom;
    if (errEl) {
      if (!cidrOk) {
        errEl.hidden = false;
        errEl.textContent = cidrError;
      } else if (aksPrivateTooSmall) {
        errEl.hidden = false;
        errEl.textContent = text("aksPrivateCidrTooSmall");
      } else if (!nameOk) {
        errEl.hidden = false;
        errEl.textContent = text("invalidVnetName");
      } else {
        errEl.hidden = true;
        errEl.textContent = "";
      }
    }
    if ($("guided-vnet")) setText("guided-vnet", formatVnetSummary(nameVal || autoVnet, cidrVal));
  }
  const namingOverrides = Object.create(null);
  let namingTouched = false;
  let namingSyncedFromServer = false;
  let namingPresetState = "caf";
  let lastFocusedTemplateInput = null;
  let serverPreviewTimer = null;
  let serverPreviewSeq = 0;
  let lastServerPreview = null;
  let lastServerPreviewKey = "";
  const DEFAULT_TYPE_CODES = {
    rg: "rg", vnet: "vnet", subnet: "snet", acr: "cr", storage: "st", share: "share",
    postgres: "psql", aks: "aks", aksnode: "rg", cae: "cae", ca: "ca", caj: "caj",
    law: "log", appi: "appi", uami: "id", entra: "app", pe: "pep", psc: "psc", dnslink: "link", kv: "kv", oai: "oai",
  };
  // The resource names that share one abbreviation.
  const TYPE_CODE_KEYS = {
    subnet: ["subnet_aca", "subnet_pe", "subnet_aks", "subnet_probe"],
    pe: ["pe_acr", "pe_key_vault", "pe_ai", "pe_file", "pe_postgres"],
    psc: ["pe_acr_psc", "pe_key_vault_psc", "pe_file_psc", "pe_postgres_psc"],
    dnslink: ["dns_link_acr", "dns_link_key_vault", "private_dns_link", "dns_link_postgres"],
    storage: ["storage_account"],
    ca: ["ca_console", "ca_operator", "ca_core", "ca_postgres"],
    uami: ["uami_console", "uami_operator", "uami_core"],
  };
  let abbreviationOffer = null;
  const keptAbbreviations = new Set();
  const MAX_LEN_BY_KEY = {
    resource_group: 90, aks_node_rg: 90, acr: 50, storage_account: 24, storage_share: 63,
    key_vault: 24, pe_key_vault: 64, pe_key_vault_psc: 80, dns_link_key_vault: 80, ai_account: 56, pe_ai: 64,
    vnet: 64, pe_file: 64, pe_file_psc: 80, pe_acr: 64, pe_acr_psc: 80, pe_postgres: 64, pe_postgres_psc: 80,
    subnet_aca: 80, subnet_pe: 80, subnet_aks: 80, subnet_probe: 80,
    private_dns_link: 80, dns_link_acr: 80, dns_link_postgres: 80,
    log_analytics: 63, app_insights: 260, aca_env: 32, ca_console: 32, ca_operator: 32,
    uami_console: 128, uami_operator: 128, uami_core: 128, uami_agent: 128,
    ca_core: 32, ca_postgres: 32, caj_pg_migrate: 32, aks_cluster: 63, aks_nodepool: 12,
    postgres: 63, entra_app: 120,
  };
  let switchingSubscription = "";
  function subscriptionOptions() {
    const listed = Array.isArray(status?.subscriptions) && status.subscriptions.length > 0 ? status.subscriptions : status?.accounts;
    return Array.isArray(listed) ? listed.filter(item => typeof item?.id === "string" && item.id) : [];
  }
  // The target is the operator's choice or the plan's subscription, else the active subscription.
  function targetSubscription() {
    if (!Array.isArray(status?.accounts) || status.accounts.length === 0) return null;
    const id = status.target_subscription_id || status.accounts[0].id;
    return subscriptionOptions().find(item => item.id.toLowerCase() === String(id).toLowerCase()) || { id, name: "" };
  }
  function formatSubscription(item) {
    return item.name ? `${item.name} (${item.id})` : item.id;
  }
  function syncTargetSubscriptionSelect() {
    const select = $("target-subscription");
    if (!select) return;
    const target = targetSubscription();
    const options = subscriptionOptions();
    if (target && !options.includes(target)) options.push(target);
    // The first account is the subscription that the Azure CLI has selected.
    const cliId = String(status?.accounts?.[0]?.id || "").toLowerCase();
    const isCli = item => Boolean(cliId) && item?.id.toLowerCase() === cliId;
    const key = JSON.stringify([locale, cliId, options.map(item => [item.id, item.name])]);
    if (select.dataset.options !== key) {
      select.replaceChildren(...options.map(item => {
        const option = document.createElement("option");
        option.value = item.id;
        option.textContent = isCli(item) ? `${formatSubscription(item)} · ${text("targetSubscriptionCli")}` : formatSubscription(item);
        return option;
      }));
      select.dataset.options = key;
    }
    select.value = switchingSubscription || target?.id || "";
    const locked = status?.subscription_locked === true;
    select.disabled = locked || options.length < 2 || Boolean(switchingSubscription);
    const helpKey = locked ? "targetSubscriptionLocked" : options.length === 1 ? "targetSubscriptionSingle" : isCli(target) ? "targetSubscriptionDefault" : "targetSubscriptionHelp";
    $("target-subscription-help").dataset.i18n = helpKey;
    setText("target-subscription-help", text(helpKey));
  }
  let networkModeTouched = false;
  let checkingNetwork = false;
  let networkCheckRun = { startedAt: 0, commands: [], checks: [] };
  let preservedConsoleAllowedCidrs = "";
  // Set while the status still names an environment that the operator already cleared from the form.
  let allowedCidrsDiscarded = false;
  function getSelectedNetworkMode() {
    return qs('input[name="network-access-mode"]:checked')?.value || status?.guided_profile?.network_access_mode || "public";
  }
  function formatNetworkModeLabel(mode) {
    if (mode === "private-backends") return text("netModePrivateBackendsTitle");
    if (mode === "full-private") return text("netModeFullPrivateTitle");
    return text("netModePublicTitle");
  }
  // Fields hidden for the selected mode are not sent, so switching modes cannot leak an old value.
  function getEgressInputs() {
    const isPrivate = getSelectedNetworkMode() !== "public";
    const mode = isPrivate ? ($("egress-mode")?.value || "") : "";
    const hub = mode === "udr" || mode === "nat" ? ($("hub-vnet-id")?.value || "").trim() : "";
    return {
      egress_mode: mode,
      hub_vnet_id: hub,
      egress_next_hop_ip: mode === "udr" ? ($("egress-next-hop-ip")?.value || "").trim() : "",
      hub_peering_name: hub ? ($("hub-peering-name")?.value || "").trim() || autoPeeringNames.hub : "",
      fdai_peering_name: hub ? ($("fdai-peering-name")?.value || "").trim() || autoPeeringNames.fdai : "",
    };
  }
  // The names that the form fills in. A field that still holds its last automatic name follows the
  // VNet names; any other value belongs to the operator.
  let autoPeeringNames = { hub: "", fdai: "" };
  function autoPeeringNamesFor(vnet, hubId) {
    const hub = /\/virtualNetworks\/([\w.-]{2,64})$/i.exec(hubId || "")?.[1] || "";
    return { hub: peeringNameFor(hub, vnet), fdai: peeringNameFor(vnet, hub) };
  }
  // The peering between the hub and the VNet that the form names. Azure allows only one, so the
  // deployment uses it whatever its name is.
  function existingPeering() {
    const { group, vnet } = ownVnetTarget();
    return selectedHub()?.peerings?.find(p => sameText(p.subscription_id, targetSubscription()?.id) &&
      sameText(p.resource_group, group) && sameText(p.vnet, vnet));
  }
  // The form values that a chosen peering replaced.
  let beforePeering = null;
  function setFieldAsOperator(id, value) {
    const input = $(id);
    if (!input || input.value.trim() === value) return;
    input.value = value;
    input.dispatchEvent(new Event("input"));
  }
  function choosePeering(vnetId) {
    const chosen = selectedHub()?.peerings?.find(p => p.vnet_id === vnetId);
    const target = ownVnetTarget();
    const next = chosen ? { group: chosen.resource_group, vnet: chosen.vnet, cidr: "" } : beforePeering;
    if (!chosen) beforePeering = null;
    else if (!beforePeering && !existingPeering()) beforePeering = { ...target, cidr: ($("vnet-cidr")?.value || "").trim() };
    if (next) {
      delete namingOverrides.resource_group;
      delete namingOverrides.vnet;
      setFieldAsOperator("resource-group", next.group);
      setFieldAsOperator("vnet-cidr", next.cidr);
      setFieldAsOperator("vnet-name", next.vnet);
    } else if ($("vnet-name")) {
      // The form already named this VNet when the page opened, so a new peering needs another one.
      $("vnet-name").focus();
      $("vnet-name").select();
    }
    egressEdited();
  }
  function syncPeeringPicker(hubId) {
    const picker = $("peering-picker");
    if (!picker) return;
    const settled = Boolean(hubSearch.state) && hubSearch.state !== "searching";
    const current = existingPeering();
    // The installation puts everything in the region and subscription of the form.
    const offered = (selectedHub()?.peerings || []).filter(p => p === current ||
      (sameText(p.subscription_id, targetSubscription()?.id) && sameText(p.region, resolveActiveRegion())));
    $("peering-picker-field").hidden = !hubId || !settled || !selectedHub();
    setPickerOptions(picker, [["", text("peeringNew")], ...offered.map(p => [p.vnet_id, [
      p.vnet, p.cidr, p.resource_group, [p.fdai_name, p.hub_name].filter(Boolean).join(" ↔ "),
      text(p.connected ? "peeringConnected" : "peeringNotConnected"),
    ].filter(Boolean).join(" · ")])], current?.vnet_id || "");
    setText("peering-picker-help", !current ? text(offered.length ? "peeringChoose" : "peeringNone")
      : [text("peeringSelected").replace("{group}", current.resource_group).replace("{vnet}", current.vnet),
        current.connected ? "" : text("peeringIncomplete")].filter(Boolean).join(" "));
  }
  // The subnets of the VNet that exists already, so the operator can use the ones that were prepared.
  let vnetSubnets = { id: "", state: "", subnets: [] };
  const pickedSubnets = {};
  let pickedSubnetsVnet = "";
  function appSubnetKey() {
    return qs('input[name="runtime-platform"]:checked')?.value === "aks" ? "subnet_aks" : "subnet_aca";
  }
  async function readVnetSubnets(id) {
    vnetSubnets = { id, state: "searching", subnets: [] };
    const found = await request(`vnet-subnets?vnet_id=${encodeURIComponent(id)}`, undefined, 60000).catch(() => null);
    if (vnetSubnets.id !== id || destroyed) return;
    vnetSubnets = { id, state: found?.state || "failed", subnets: Array.isArray(found?.subnets) ? found.subnets : [] };
    renderTelemetryAndArch();
    controls();
  }
  // Why the installation cannot use a subnet, or an empty text.
  function subnetProblem(key, subnet) {
    const size = Number(subnet.cidr.split("/")[1]);
    const limit = { subnet_aca: 27, subnet_aks: 25 }[key] || 27;
    if (["gatewaysubnet", "azurefirewallsubnet", "azurebastionsubnet"].includes(subnet.name.toLowerCase())) return text("subnetReserved");
    if (subnet.service && !(key === "subnet_aca" && sameText(subnet.service, "Microsoft.App/environments"))) return text("subnetOtherService");
    if (key === "subnet_aca" && subnet.used) return text("subnetUsed");
    return size > limit ? text("subnetSmall").replace("{size}", limit) : "";
  }
  function syncSubnetPickers() {
    // The server answers only for a VNet that the search found.
    const { group, vnet } = ownVnetTarget();
    const id = hubSearch.state === "ready" && targetSubscription()?.id && group && vnet
      ? `/subscriptions/${targetSubscription().id}/resourceGroups/${group}/providers/Microsoft.Network/virtualNetworks/${vnet}` : "";
    if (id !== vnetSubnets.id && !["working", "review"].includes(status?.phase)) {
      // A subnet belongs to its VNet, so another VNet starts without a choice. A new search keeps the choice.
      if (id && id !== pickedSubnetsVnet) {
        for (const key of Object.keys(pickedSubnets)) {
          if (namingOverrides[key] === pickedSubnets[key]) delete namingOverrides[key];
          delete pickedSubnets[key];
        }
        pickedSubnetsVnet = id;
      }
      if (id) readVnetSubnets(id);
      else vnetSubnets = { id: "", state: "", subnets: [] };
    }
    const ready = Boolean(id) && vnetSubnets.id === id && vnetSubnets.state === "ready" && vnetSubnets.subnets.length > 0;
    const rows = ready ? plannedRowsNow() : [];
    let shown = false;
    for (const [side, key] of [["app", appSubnetKey()], ["endpoint", "subnet_pe"]]) {
      const planned = rows.find(row => row.key === key);
      $(`${side}-subnet-field`).hidden = !planned;
      if (!planned) continue;
      shown = true;
      const picker = $(`${side}-subnet-picker`);
      const taken = rows.find(row => row.key === (side === "app" ? "subnet_pe" : appSubnetKey()))?.name;
      const current = vnetSubnets.subnets.find(subnet => sameText(subnet.name, planned.name));
      const problems = new Map(vnetSubnets.subnets.map(subnet => [subnet.name, subnet === current ? "" : sameText(subnet.name, taken) ? text("subnetTaken") : subnetProblem(key, subnet)]));
      setPickerOptions(picker, [["", text("subnetNew")], ...vnetSubnets.subnets.map(subnet => [subnet.name, [
        subnet.name, subnet.cidr, subnet.route_table, problems.get(subnet.name),
      ].filter(Boolean).join(" · ")])], current?.name || "");
      for (const option of picker.options) option.disabled = Boolean(option.value && problems.get(option.value));
    }
    $("subnet-picker-help").hidden = !shown;
    if (shown) setText("subnet-picker-help", text("subnetPickerHelp"));
  }
  function chooseSubnet(key, name) {
    if (name) namingOverrides[key] = pickedSubnets[key] = name;
    else { delete namingOverrides[key]; delete pickedSubnets[key]; }
    namingTouched = true;
    egressEdited();
  }
  function syncPeeringNames() {
    // A plan or a running installation keeps the names it was made with, also when they are empty.
    const fixed = ["working", "review"].includes(status?.phase);
    const vnet = ($("vnet-name")?.value || "").trim();
    const next = fixed || !isValidVnetName(vnet) ? { hub: "", fdai: "" } : autoPeeringNamesFor(vnet, $("hub-vnet-id")?.value.trim());
    const existing = existingPeering();
    for (const side of ["hub", "fdai"]) {
      const input = $(`${side}-peering-name`);
      if (!input) continue;
      const used = existing?.[`${side}_name`] || "";
      if (used) next[side] = used;
      input.readOnly = Boolean(used);
      input.placeholder = next[side];
      const value = input.value.trim();
      if (used) input.value = used;
      else if (document.activeElement !== input && (!value || value === autoPeeringNames[side])) input.value = next[side];
      // The field is often narrower than the name.
      input.title = input.value;
    }
    autoPeeringNames = next;
    const helpKey = existing?.hub_name && existing?.fdai_name ? "peeringNameFixed" : "peeringNameHelp";
    $("fdai-peering-name-help").dataset.i18n = helpKey;
    setText("fdai-peering-name-help", text(helpKey));
  }
  // A value that belongs to another scope is not sent, so the plan never shows an unused choice.
  let observeTouched = false;
  // Selected entries: "<subscription>" for all of it, or "<subscription>/<resource group>".
  const observeSelected = new Set();
  const observeOpen = new Set();
  let observeOptions = { state: "", key: "", groups: [], truncated: false, installedState: "", installed: null };
  let observeLookup = null;
  let observeLookupTimer = null;
  let observeTimerKey = "";
  function setObserveSelected(targets) {
    observeSelected.clear();
    for (const target of targets || []) observeSelected.add(target);
  }
  function getObserveInputs() {
    const scope = $("observe-scope")?.value || "management-group";
    return {
      observe_scope: scope,
      observe_management_group: scope === "management-group" ? ($("observe-management-group")?.value || "").trim() : "",
      observe_reader_group: scope !== "management-group" ? ""
        : $("observe-reader-group")?.value === "existing" ? ($("observe-reader-group-id")?.value || "").trim() || "?"
        : $("observe-reader-group")?.value || "",
      observe_resource_groups: scope === "rg" ? ($("observe-resource-groups")?.value || "").split(",").map(v => v.trim()).filter(Boolean).join(",") : "",
      observe_targets: scope === "selected" ? [...observeSelected].sort().join(",") : "",
    };
  }
  function observeOptionsKey() {
    return JSON.stringify([hubSearchKey(), ownVnetTarget().group.toLowerCase()]);
  }
  // The scope of the FDAI that is already installed in the target resource group.
  function installedObserve() {
    return observeOptions.state && observeOptions.key === observeOptionsKey() ? observeOptions.installed : null;
  }
  function readObserveOptions(force = false) {
    const key = observeOptionsKey();
    if (!connected || subscriptionOptions().length === 0 || (!force && observeOptions.key === key)) return observeLookup;
    observeOptions = { ...observeOptions, state: "searching", key, installedState: "", installed: null };
    const own = ownVnetTarget().group;
    const lookup = request(`observe-options?resource_group=${encodeURIComponent(own)}`, undefined, 60000).catch(() => null).then(found => {
      if (observeOptions.key !== key || observeLookup !== lookup) return;
      observeOptions = {
        state: typeof found?.state === "string" ? found.state : "failed", key, truncated: found?.truncated === true,
        groups: Array.isArray(found?.resource_groups) ? found.resource_groups.filter(g => typeof g?.name === "string" && typeof g.subscription_id === "string") : [],
        installedState: typeof found?.installed_state === "string" ? found.installed_state : "failed",
        installed: found?.installed && typeof found.installed.observe_scope === "string" ? found.installed : null,
      };
      observeLookup = null;
      syncObserveUi();
      renderTelemetryAndArch();
      controls();
    });
    observeLookup = lookup;
    return lookup;
  }
  // A plan must not start with the default scope while the scope of the installation is still being read.
  async function settleObserveOptions() {
    clearTimeout(observeLookupTimer);
    observeTimerKey = "";
    if (!observeTouched) await readObserveOptions();
  }
  function scheduleObserveOptions() {
    const key = observeOptionsKey();
    if (observeOptions.key === key || observeTimerKey === key || !$("observe-scope-field")?.getClientRects().length) return;
    observeTimerKey = key;
    clearTimeout(observeLookupTimer);
    // The resource group name can change with every typed letter.
    observeLookupTimer = setTimeout(() => { observeTimerKey = ""; if (!destroyed) { readObserveOptions(); syncObserveUi(); } }, observeOptions.key ? 700 : 0);
  }
  function describeObserveTargets(targets) {
    const bySub = new Map();
    for (const target of targets) {
      const [id, group] = String(target).split("/");
      if (!bySub.has(id)) bySub.set(id, []);
      if (group) bySub.get(id).push(group);
    }
    return [...bySub].map(([id, groups]) => {
      const name = subscriptionOptions().find(item => sameText(item.id, id))?.name || id;
      return `${name}: ${groups.length ? groups.join(", ") : text("observeWhole")}`;
    }).join(" · ");
  }
  function observeCheck(target, label, note, { checked, disabled = false, mixed = false }) {
    const row = document.createElement("label");
    row.className = "observe-check";
    const box = document.createElement("input");
    box.type = "checkbox";
    box.dataset.observeTarget = target;
    box.checked = checked;
    box.disabled = disabled;
    box.indeterminate = mixed;
    const words = document.createElement("span");
    words.textContent = label;
    if (note) {
      const small = document.createElement("small");
      small.textContent = note;
      words.append(small);
    }
    row.append(box, words);
    return row;
  }
  function observeRows() {
    const own = { id: String(targetSubscription()?.id || "").toLowerCase(), group: ownVnetTarget().group };
    const known = observeOptions.state === "ready";
    const subs = subscriptionOptions().map(item => ({ id: item.id.toLowerCase(), name: item.name || item.id, listed: true, groups: [] }));
    const at = id => subs.find(item => item.id === id) || (subs.push({ id, name: id, listed: false, groups: [] }), subs[subs.length - 1]);
    for (const group of observeOptions.groups) at(group.subscription_id.toLowerCase()).groups.push({ name: group.name, listed: true });
    const add = (id, name, extra) => {
      const { groups } = at(id);
      if (!groups.some(group => sameText(group.name, name))) groups.push({ name, listed: false, ...extra });
    };
    if (own.id && own.group) add(own.id, own.group, { own: true });
    for (const target of observeSelected) {
      const [id, group] = target.split("/");
      if (group) add(id, group, {}); else at(id);
    }
    for (const sub of subs) {
      sub.install = sub.id === own.id;
      for (const group of sub.groups) group.own ||= sub.install && sameText(group.name, own.group);
      sub.groups.sort((a, b) => Number(Boolean(b.own)) - Number(Boolean(a.own)) || a.name.localeCompare(b.name));
    }
    return { known, subs: subs.sort((a, b) => Number(b.install) - Number(a.install) || a.name.localeCompare(b.name)) };
  }
  function renderObserveTargets() {
    const list = $("observe-target-list");
    if (!list) return;
    const { known, subs } = observeRows();
    const filter = ($("observe-target-filter")?.value || "").trim().toLowerCase();
    const key = JSON.stringify([locale, known, observeOptions.state, subs, filter, [...observeSelected], [...observeOpen]]);
    const groups = [...observeSelected].filter(target => target.includes("/")).length;
    setText("observe-target-count", observeSelected.size === 0 ? ""
      : text("observeCount").replace("{subs}", observeSelected.size - groups).replace("{groups}", groups));
    const message = { searching: "observeSearchBusy", no_permission: "observeSearchDenied", ready: observeOptions.truncated ? "observeSearchPartial" : "observeSelectedHelp" };
    setText("observe-target-status", text(observeOptions.state ? message[observeOptions.state] || "observeSearchFailed" : "observeSearchBusy"));
    $("observe-search-again").setAttribute("aria-disabled", String(observeOptions.state === "searching"));
    if (list.dataset.key === key) return;
    list.dataset.key = key;
    const active = list.contains(document.activeElement) ? document.activeElement.dataset : null;
    const { scrollTop } = list;
    const rows = [];
    for (const sub of subs) {
      const subHit = !filter || sub.name.toLowerCase().includes(filter) || sub.id.includes(filter);
      const shown = subHit ? sub.groups : sub.groups.filter(group => group.name.toLowerCase().includes(filter));
      if (!subHit && shown.length === 0) continue;
      const whole = observeSelected.has(sub.id);
      const some = [...observeSelected].some(target => target.startsWith(`${sub.id}/`));
      const open = observeOpen.has(sub.id) || (Boolean(filter) && !subHit);
      const box = document.createElement("div");
      box.className = "observe-sub";
      const head = document.createElement("div");
      head.className = "observe-sub-row";
      const label = sub.install ? `${sub.name} (${text("observeInstallSub")})` : sub.name;
      head.append(observeCheck(sub.id, label, !sub.listed ? text("observeMissing") : whole ? text("observeWholeSub") : sub.id, { checked: whole, mixed: some && !whole }));
      const toggle = document.createElement("button");
      toggle.type = "button";
      toggle.className = "link-btn";
      toggle.dataset.observeOpen = sub.id;
      toggle.setAttribute("aria-expanded", String(open));
      toggle.textContent = `${open ? "▾" : "▸"} ${text("observeShowGroups").replace("{count}", sub.groups.length)}`;
      head.append(toggle);
      box.append(head);
      if (open) {
        const inner = document.createElement("div");
        inner.className = "observe-groups";
        for (const group of shown) {
          const target = `${sub.id}/${group.name}`;
          const note = whole ? text("observeInSub") : group.own ? text("observeOwnGroup") : known && !group.listed ? text("observeMissing") : "";
          const checked = whole || [...observeSelected].some(item => sameText(item, target));
          inner.append(observeCheck(target, group.name, note, { checked, disabled: whole }));
        }
        if (shown.length === 0) {
          const none = document.createElement("p");
          none.className = "hint";
          none.textContent = text(known ? "observeNoGroups" : observeOptions.state === "searching" ? "observeSearchBusy" : "observeSearchFailed");
          inner.append(none);
        }
        box.append(inner);
      }
      rows.push(box);
    }
    if (rows.length === 0) {
      const none = document.createElement("p");
      none.className = "hint observe-sub-row";
      none.textContent = text("observeNoMatch");
      rows.push(none);
    }
    list.replaceChildren(...rows);
    list.scrollTop = scrollTop;
    if (active) {
      const same = [...list.querySelectorAll("input, button")].find(node => active.observeTarget
        ? node.dataset.observeTarget === active.observeTarget : node.dataset.observeOpen === active.observeOpen);
      same?.focus({ preventScroll: true });
    }
  }
  function toggleObserveTarget(target, on) {
    const [id, group] = target.split("/");
    for (const item of [...observeSelected]) {
      // A whole subscription replaces its single groups.
      if (sameText(item, target) || (!group && item.startsWith(`${id}/`))) observeSelected.delete(item);
    }
    if (on) observeSelected.add(target);
    observeEdited();
  }
  function observeEdited() {
    observeTouched = true;
    syncObserveUi();
    renderTelemetryAndArch();
    controls();
  }
  function syncObserveNote(observe) {
    const note = $("observe-installed-note");
    if (!note) return;
    const installed = installedObserve();
    const failed = observeOptions.key === observeOptionsKey() && !["", "none", "ready"].includes(observeOptions.installedState);
    const list = value => (Array.isArray(value) ? value : String(value || "").split(",")).map(v => v.trim().toLowerCase()).filter(Boolean).sort().join(",");
    const same = installed && ["observe_scope", "observe_management_group", "observe_resource_groups", "observe_targets"]
      .every(field => list(observe[field]) === list(installed[field]));
    const message = installed
      ? same ? text("observeInstalledSame") : text("observeInstalledOther").replace("{scope}", () => observeScopeName(installed))
      : failed ? text("observeInstalledUnknown") : "";
    note.hidden = !message;
    if (note.textContent !== message) note.textContent = message;
  }
  function syncObserveUi() {
    const profile = status?.guided_profile || {};
    scheduleObserveOptions();
    if (!observeTouched && $("observe-scope") && !document.activeElement?.closest?.("#observe-scope-field")) {
      // A new setup starts from the scope of the FDAI that is already installed, so it never widens it.
      const isDefault = (profile.observe_scope || "management-group") === "management-group" && !profile.observe_management_group;
      // A plan or run of this session has an approved scope, which stays.
      const approved = Boolean(status?.review || status?.execution) || status?.phase === "working";
      const saved = isDefault && !approved ? installedObserve() || profile : profile;
      $("observe-scope").value = saved.observe_scope || "management-group";
      $("observe-management-group").value = saved.observe_management_group || "";
      const readers = saved.observe_reader_group === "individual" ? "" : saved.observe_reader_group || "";
      $("observe-reader-group").value = ["", "create"].includes(readers) ? readers : "existing";
      $("observe-reader-group-id").value = ["", "create"].includes(readers) ? "" : readers;
      $("observe-resource-groups").value = (saved.observe_resource_groups || []).join(", ");
      setObserveSelected(saved.observe_targets);
    }
    const observe = getObserveInputs();
    if ($("observe-management-group-field")) $("observe-management-group-field").hidden = observe.observe_scope !== "management-group";
    if ($("observe-reader-group-id")) $("observe-reader-group-id").hidden = $("observe-reader-group").value !== "existing";
    if ($("observe-resource-groups-field")) $("observe-resource-groups-field").hidden = observe.observe_scope !== "rg";
    if ($("observe-targets-field")) $("observe-targets-field").hidden = observe.observe_scope !== "selected";
    if (observe.observe_scope === "selected") renderObserveTargets();
    syncObserveNote(observe);
    const error = observeInputError(observe);
    if ($("observe-scope-error")) {
      $("observe-scope-error").hidden = !error;
      setText("observe-scope-error", error ? bootstrapErrorMessage(error, locale) : "");
    }
    $("observe-management-group")?.setAttribute("aria-invalid", String(error === "invalid_observe_management_group"));
    $("observe-reader-group-id")?.setAttribute("aria-invalid", String(error === "invalid_observe_reader_group"));
    $("observe-resource-groups")?.setAttribute("aria-invalid", String(/resource_groups/.test(error)));
    return error;
  }
  let aiModelTouched = false;
  function getAiModelInput() {
    return $("ai-model")?.value === "existing" ? "existing" : "auto";
  }
  function syncAiModelUi() {
    if ($("ai-model") && !aiModelTouched && document.activeElement !== $("ai-model")) {
      $("ai-model").value = status?.guided_profile?.ai_model || "auto";
    }
  }
  function observeScopeName(source) {
    const names = source.observe_resource_groups || [];
    return {
      selected: describeObserveTargets(source.observe_targets || []),
      subscription: text("observeSub"),
      rg: names.length ? `${text("observeRgNamed")} ${names.join(", ")}` : text("observeRgOwn"),
    }[source.observe_scope] || (source.observe_management_group ? `${text("observeMgNamed")} ${source.observe_management_group}` : text("observeRootMg"));
  }
  function formatObserveScope(source) {
    return `${observeScopeName(source)} · ${text("observeReviewNote")}`;
  }
  // The field shows the signed-in person until the operator edits it. That default is not sent,
  // because the deploy script already makes the signed-in user the Owner.
  let consoleOwnerEdited = false;
  let consoleOwnerCheck = { value: "", state: "", name: "" };
  function signedInOwner() {
    const account = status?.accounts?.[0];
    if (!account || isManagedIdentityAccount(account)) return "";
    const user = String(account.user || "").trim();
    return isValidConsoleOwnerId(user) ? user : "";
  }
  function consoleOwnerValue() {
    const value = ($("console-owner-id")?.value || "").trim();
    return sameText(value, signedInOwner()) ? "" : value;
  }
  function syncConsoleOwner() {
    const input = $("console-owner-id");
    if (!input) return;
    if (!consoleOwnerEdited && document.activeElement !== input) {
      const next = status?.guided_profile?.console_owner_id || signedInOwner();
      if (input.value !== next) input.value = next;
    }
    const help = $("console-owner-id-help");
    help.dataset.i18n = isManagedIdentityAccount(status?.accounts?.[0]) ? "consoleOwnerIdHelpMi" : "consoleOwnerIdHelp";
    setText("console-owner-id-help", text(help.dataset.i18n));
    const value = consoleOwnerValue();
    const state = value && sameText(value, consoleOwnerCheck.value) ? consoleOwnerCheck.state : "";
    const statusKey = { checking: "consoleOwnerChecking", found: "consoleOwnerFound", unknown: "consoleOwnerUnknown" }[state];
    setText("console-owner-id-status", statusKey ? text(statusKey).replace("{name}", consoleOwnerCheck.name || value) : "");
    const errorKey = { not_found: "consoleOwnerNotFound", ambiguous: "consoleOwnerAmbiguous" }[state] ||
      (isValidConsoleOwnerId(value) || document.activeElement === input ? "" : "invalidConsoleOwnerId");
    $("console-owner-id-error").hidden = !errorKey;
    setText("console-owner-id-error", errorKey ? text(errorKey) : "");
    input.setAttribute("aria-invalid", String(Boolean(errorKey)));
  }
  // Resolves to false when the directory says that the entered person cannot be the Owner.
  async function checkConsoleOwner() {
    const value = consoleOwnerValue();
    if (!value || !isValidConsoleOwnerId(value)) { syncConsoleOwner(); return !value; }
    if (!sameText(value, consoleOwnerCheck.value) || ["", "unknown"].includes(consoleOwnerCheck.state)) {
      const current = { value, state: "checking", name: "" };
      consoleOwnerCheck = current;
      current.done = request("console-owner", { console_owner_id: value }, 45000).catch(() => null).then(found => {
        current.state = ["found", "not_found", "ambiguous"].includes(found?.state) ? found.state : "unknown";
        current.name = typeof found?.display_name === "string" ? found.display_name : "";
        if (consoleOwnerCheck === current) syncConsoleOwner();
      });
      syncConsoleOwner();
    }
    // A click on the plan button also ends the edit, so both wait for the same request.
    await consoleOwnerCheck.done;
    return sameText(value, consoleOwnerValue()) && !["not_found", "ambiguous"].includes(consoleOwnerCheck.state);
  }
  // Hub VNets and next hops that the server found in Azure. The pickers write to the same text
  // inputs that manual entry uses, so validation, checks and the plan see no difference.
  const HUB_MANUAL = "manual";
  let hubSearch = { state: "", key: "", vnets: [], truncated: false };
  const hubManual = { vnet: false, hop: false };
  const sameText = (a, b) => String(a || "").toLowerCase() === String(b || "").toLowerCase();
  function hubSearchKey() {
    const accounts = Array.isArray(status?.accounts) ? status.accounts : [];
    return JSON.stringify([targetSubscription()?.id, accounts[0]?.tenant_id, accounts[0]?.user, subscriptionOptions().map(item => item.id)]);
  }
  // The VNet of this installation. The resource group field shows the default name for a moment while the
  // page changes to the live plan, so a name that the naming rules generate comes from the planned names.
  function ownVnetTarget() {
    const shown = id => ($(id)?.value || $(id)?.placeholder || "").trim();
    let group = shown("resource-group");
    if (!rgManuallyEdited && !serverCustomResourceGroup() && getSelectedInstallTarget() !== "lifecycle-hub") {
      const rt = qs('input[name="runtime-platform"]:checked')?.value || "container-apps";
      group = computeClientPlannedResources(rt, "", resolveActiveRegion()).find(row => row.key === "resource_group")?.name || group;
    }
    return { group, vnet: shown("vnet-name") };
  }
  // The server leaves out the saved target VNet. This also covers names that are not saved yet.
  function hubCandidates() {
    const own = ownVnetTarget();
    return hubSearch.vnets.filter(v => !(sameText(v.subscription_id, targetSubscription()?.id) &&
      sameText(v.resource_group, own.group) && sameText(v.name, own.vnet)));
  }
  function selectedHub() {
    const id = ($("hub-vnet-id")?.value || "").trim();
    return id ? hubCandidates().find(v => sameText(v.id, id)) : undefined;
  }
  // Azure refuses to connect a VNet to a hub that already has a peer with the same range, so the page
  // says so before the network test does.
  function vnetCidrErrorText(raw) {
    const key = vnetCidrErrorKey(raw);
    const hub = key || !getEgressInputs().hub_vnet_id ? undefined : selectedHub();
    if (!hub) return key ? text(key) : "";
    const target = ownVnetTarget();
    const own = `/subscriptions/${targetSubscription()?.id}/resourceGroups/${target.group}/providers/Microsoft.Network/virtualNetworks/${target.vnet}`;
    const inUse = (hub.used_ranges || []).filter(range => !sameText(range.vnet_id, own));
    const hit = overlappingRange(raw, inUse);
    if (!hit) return "";
    const known = hubSearch.vnets.flatMap(v => v.used_ranges || []);
    const free = freeRangeAfter(raw, known);
    return text("vnetCidrInUse").replace("{cidr}", hit.cidr).replace("{vnet}", hit.vnet)
      .replace("{example}", free ? text("vnetCidrInUseExample").replace("{free}", free) : "");
  }
  function onlyNextHop(hub) {
    return hub && !hubSearch.truncated && hub.next_hops.length === 1 ? hub.next_hops[0].ip : "";
  }
  function egressEdited() {
    networkModeTouched = true;
    syncNetworkAccessUi();
    renderTelemetryAndArch();
    controls();
  }
  // Fills empty fields when Azure has exactly one match. Returns true when it changed a field.
  function preselectHub() {
    if (getEgressInputs().egress_mode !== "udr" || !["ready", "empty"].includes(hubSearch.state)) return false;
    if (["working", "review"].includes(status?.phase)) return false;
    const vnetInput = $("hub-vnet-id");
    const hopInput = $("egress-next-hop-ip");
    let changed = false;
    if (!vnetInput.value.trim() && !hubManual.vnet) {
      const only = onlyHubCandidate(hubCandidates(), hopInput.value.trim(), hubSearch.truncated);
      if (only) { vnetInput.value = only.id; changed = true; }
    }
    const hop = onlyNextHop(selectedHub());
    if (hop && !hopInput.value.trim() && !hubManual.hop) { hopInput.value = hop; changed = true; }
    return changed;
  }
  async function searchHubNetworks(force = false) {
    const key = hubSearchKey();
    if (!connected || hubSearch.state === "searching" || (!force && hubSearch.key === key)) return;
    hubSearch = { ...hubSearch, state: "searching", key, vnets: hubSearch.key === key ? hubSearch.vnets : [] };
    syncHubPickers();
    let found;
    try { found = await request("hub-networks", undefined, 60000); }
    catch { found = null; }
    const vnets = Array.isArray(found?.hub_vnets)
      ? found.hub_vnets.filter(v => typeof v?.id === "string" && Array.isArray(v.next_hops))
      : [];
    hubSearch = { state: typeof found?.state === "string" ? found.state : "failed", key, vnets, truncated: found?.truncated === true };
    // Another subscription or account starts a new search in syncHubPickers.
    if (hubSearchKey() === key && preselectHub()) egressEdited();
    else { renderTelemetryAndArch(); controls(); }
  }
  function setPickerOptions(select, options, value) {
    const key = JSON.stringify(options);
    if (select.dataset.options !== key) {
      select.replaceChildren(...options.map(([optionValue, label]) => {
        const option = document.createElement("option");
        option.value = optionValue;
        option.textContent = label;
        return option;
      }));
      select.dataset.options = key;
    }
    select.value = value;
  }
  function hubSearchMessage(vnets) {
    const key = {
      searching: "hubSearchBusy", empty: "hubSearchEmpty", not_signed_in: "hubSearchSignIn", no_permission: "hubSearchDenied",
    }[hubSearch.state];
    if (key || !hubSearch.state) return key ? text(key) : "";
    if (hubSearch.state !== "ready") return text("hubSearchFailed");
    if (vnets.length === 0) return text("hubSearchEmpty");
    const usable = vnets.filter(v => v.next_hops.length > 0).length;
    const count = text("hubSearchReady").replace("{count}", vnets.length).replace("{usable}", usable);
    return hubSearch.truncated ? `${count} ${text("hubSearchPartial")}` : count;
  }
  function syncHubPickers() {
    const vnetPicker = $("hub-vnet-picker");
    const hopPicker = $("next-hop-picker");
    const { egress_mode: mode, hub_vnet_id: hubId, egress_next_hop_ip: hopIp } = getEgressInputs();
    if (!vnetPicker || !hopPicker || !["udr", "nat"].includes(mode)) return;
    searchHubNetworks();
    const udr = mode === "udr";
    const searching = hubSearch.state === "searching";
    const settled = Boolean(hubSearch.state) && !searching;
    const vnets = hubCandidates();
    const hub = selectedHub();
    const manualVnet = hubManual.vnet || (udr && !hubId && settled && vnets.length === 0);
    const vnetOptions = [["", text(!udr ? "hubNone" : searching && vnets.length === 0 ? "hubSearching" : "hubChoose")]];
    for (const v of vnets) {
      vnetOptions.push([v.id, [
        v.name, v.resource_group, v.subscription_name || v.subscription_id, v.region,
        v.has_gateway ? text("hubGateway") : "", v.next_hops.length ? "" : text("hubNoNextHop"),
      ].filter(Boolean).join(" · ")]);
    }
    // A value from the start options stays selected although the search does not list it.
    if (hubId && !hub && !manualVnet) vnetOptions.push([hubId, settled ? `${hubId.split("/").pop()} · ${text("hubNotFound")}` : hubId.split("/").pop()]);
    vnetOptions.push([HUB_MANUAL, text("hubEnterManually")]);
    setPickerOptions(vnetPicker, vnetOptions, manualVnet ? HUB_MANUAL : hub ? hub.id : hubId);
    $("hub-vnet-manual").hidden = !manualVnet;
    setText("hub-search-status", hubSearchMessage(vnets));
    $("hub-search-again").setAttribute("aria-disabled", String(searching));

    const hops = hub ? hub.next_hops : [];
    const listed = hops.some(h => h.ip === hopIp);
    const noneFound = settled && Boolean(hubId) && hops.length === 0;
    const manualHop = hubManual.hop || (!hopIp && (noneFound || (manualVnet && !hub)));
    const hopOptions = [["", text(hubId || manualVnet ? "nextHopChoose" : "nextHopChooseHub")]];
    for (const h of hops) {
      hopOptions.push([h.ip, `${h.ip} · ${h.name} · ${text(h.kind === "firewall" ? "nextHopFirewall" : "nextHopLoadBalancer")}`]);
    }
    if (hopIp && !listed && !manualHop) hopOptions.push([hopIp, settled ? `${hopIp} · ${text("hubNotFound")}` : hopIp]);
    hopOptions.push([HUB_MANUAL, text("hubEnterManually")]);
    setPickerOptions(hopPicker, hopOptions, manualHop ? HUB_MANUAL : hopIp);
    $("next-hop-manual").hidden = !manualHop;
    setText("next-hop-status", hub && settled && hops.length === 0 ? text("nextHopNoneFound") : "");
  }
  // Only an installation that predates internal ingress still has a public Console to restrict.
  function acceptsAllowedCidrs() {
    return getSelectedNetworkMode() === "private-backends" && $("egress-mode")?.value === "existing";
  }
  function sameEgressAsServer() {
    const srv = status?.guided_profile || {};
    return getSelectedNetworkMode() === (srv.network_access_mode || "public") &&
      Object.entries(getEgressInputs()).every(([key, value]) => value === (srv[key] || ""));
  }
  function networkPreflightRows() {
    return Array.isArray(lastPreflight?.checks)
      ? lastPreflight.checks.filter(chk => String(chk?.id || "").startsWith("network:"))
      : [];
  }
  function checkStatusLabel(value) {
    const keys = { pass: "checkPass", warn: "checkWarn", fail: "checkFail" };
    return text(keys[value] || "checkUnverified");
  }
  function renderNetworkChecks(list, checks) {
    if (!list) return;
    list.replaceChildren(...checks.map(chk => {
      const li = document.createElement("li");
      li.className = "preflight-item";
      const dot = document.createElement("span");
      dot.className = "pf-dot";
      dot.dataset.status = chk.status || "unverified";
      dot.setAttribute("aria-hidden", "true");
      const body = document.createElement("div");
      const title = document.createElement("strong");
      title.textContent = `${(locale === "ko" && chk.label_ko) ? chk.label_ko : (chk.label || chk.id)} · ${checkStatusLabel(chk.status)}`;
      const detail = document.createElement("div");
      detail.className = "muted";
      detail.textContent = (locale === "ko" && chk.detail_ko) ? chk.detail_ko : (chk.detail || "");
      body.append(title, detail);
      li.append(dot, body);
      return li;
    }));
  }
  function syncNetworkCheckUi() {
    const box = $("network-check-box");
    if (!box) return;
    const egress = getEgressInputs();
    const checkable = ["udr", "nat"].includes(egress.egress_mode);
    box.hidden = !checkable;
    const btn = $("check-network");
    if (btn) {
      btn.disabled = checkingNetwork || !connected || pending || Boolean(egressInputError(getSelectedNetworkMode(), egress));
    }
    // A result for another range would say that the new one failed too.
    const sameRange = ($("vnet-cidr")?.value || "").trim() === (status?.guided_profile?.vnet_cidr || "");
    const current = checkable && !checkingNetwork && sameEgressAsServer() && sameRange;
    const rows = checkingNetwork ? networkCheckRun.checks : current ? networkPreflightRows() : [];
    if (btn) {
      const label = text(checkingNetwork ? "checkNetworkBusy" : rows.length ? "checkNetworkAgain" : "checkNetwork");
      if (btn.textContent !== label) btn.replaceChildren(...(checkingNetwork ? [activityDots()] : []), label);
      // Until there is a result, the check is the next thing to do here.
      btn.classList.toggle("secondary", !checkingNetwork && rows.length > 0);
    }
    const key = `${locale}:${JSON.stringify(rows)}`;
    const list = $("network-check-list");
    if (list.dataset.key !== key) {
      list.dataset.key = key;
      renderNetworkChecks(list, rows);
    }
    renderNetworkCheckRun(checkingNetwork || (current && rows.length > 0));
  }
  function renderNetworkCheckRun(shown) {
    $("network-check-live").hidden = !checkingNetwork;
    if (checkingNetwork) setText("network-check-now", text("checkNetworkNow")(Math.floor((Date.now() - networkCheckRun.startedAt) / 1000), networkCheckRun.checks.length));
    const commands = networkCheckRun.commands;
    $("network-check-commands").hidden = !shown || commands.length === 0;
    setText("network-check-commands-title", text("checkNetworkCommands")(commands.length));
    const box = $("network-check-commands-text");
    const lines = commands.map(command => `$ ${command}`).join("\n");
    if (box.textContent !== lines) {
      const atEnd = box.scrollHeight - box.scrollTop - box.clientHeight < 24;
      box.textContent = lines;
      if (atEnd) box.scrollTop = box.scrollHeight;
    }
  }
  /** Shows the results and commands of the running check. It never changes the wizard's own state. */
  async function readNetworkCheckRun() {
    const found = await request("status", undefined, 10000).then(s => s?.network_test?.check, () => null);
    if (!found || !Array.isArray(found.commands) || !Array.isArray(found.checks)) return;
    // Before the new check starts, the Hub still holds the last one.
    if (checkingNetwork && found.running !== true) return;
    networkCheckRun.commands = found.commands.map(String);
    networkCheckRun.checks = found.checks;
    syncNetworkCheckUi();
  }
  async function watchNetworkCheck() {
    const clock = setInterval(() => { if (checkingNetwork && !destroyed) renderNetworkCheckRun(true); }, 1000);
    while (checkingNetwork && !destroyed) {
      await readNetworkCheckRun();
      await new Promise(done => { setTimeout(done, 600); });
    }
    clearInterval(clock);
  }
  function renderNetworkTestNow() {
    if (!networkTestRunning()) return;
    const test = status.network_test;
    const steps = networkTestSteps(test.progress);
    const at = steps.findIndex(step => step.state === "active");
    if (at < 0) return;
    const elapsed = formatElapsedBetween(test.job.started_at, null);
    setText("network-test-now", `${text("networkTestStep")[steps[at].id] || steps[at].id}${elapsed ? ` · ${spoken(elapsed)}` : ""}`);
    setText("network-test-badge", text("networkTestRunning")(at + 1, steps.length));
    $("network-test-bar").firstElementChild.style.width = `${Math.round((at + 1) / steps.length * 100)}%`;
  }
  function renderNetworkTestSteps(test) {
    for (const id of ["network-test-live", "network-test-now", "network-test-bar"]) $(id).hidden = !test;
    const live = $("network-test-live"), run = test ? String(test.job?.started_at || "running") : "";
    // Each test opens its steps and log once. After that, the operator decides.
    if (live.dataset.run !== run) {
      live.dataset.run = run;
      live.open = Boolean(run);
      if (run) requestAnimationFrame(() => live.scrollIntoView({ behavior: "smooth", block: "nearest" }));
    }
    if (!test) return;
    const steps = networkTestSteps(test.progress);
    const at = steps.findIndex(step => step.state === "active");
    const names = text("networkTestStep");
    renderNetworkTestNow();
    const key = `${locale}:${steps[at].id}`;
    const list = $("network-test-steps");
    if (list.dataset.key === key && list.childElementCount) return;
    list.dataset.key = key;
    list.replaceChildren(...steps.map(step => {
      const li = document.createElement("li");
      li.dataset.state = step.state;
      if (step.state === "active") li.setAttribute("aria-current", "step");
      li.textContent = names[step.id] || step.id;
      if (step.state === "active") li.prepend(activityDots());
      return li;
    }));
  }
  // `resume` is the name of the button that continues a failed installation. It is empty for an open plan.
  function renderNetworkTest({ net, blockers, failed, testFirst, expired, target, resume = "" }) {
    const card = $("network-test-card");
    card.hidden = !net.visible;
    if (card.hidden) return;
    const test = status.network_test;
    card.dataset.state = net.running ? "now" : net.passed ? "done" : failed ? "fail" : "";
    const checks = net.running ? (Array.isArray(test.progress?.checks) ? test.progress.checks : []) : blockers.length ? blockers : net.checks;
    const count = value => checks.filter(chk => chk.status === value).length;
    const hosts = blockers.length ? [] : blockedHosts(checks);
    $("network-test-tag").hidden = net.running || net.passed || failed;
    const recommended = net.recommended || Boolean(resume), after = text("networkTestAfter");
    $("network-test-tag").dataset.kind = recommended ? "recommended" : "optional";
    setText("network-test-tag", text(recommended ? "tagRecommended" : "tagOptional"));
    if (!net.running) {
      setText("network-test-badge", blockers.length ? text("networkTestFixFirst")
        : net.passed ? text("networkTestPassed")(count("pass"), checks.length - count("pass"))
        : net.phase === "failed" ? text("networkTestFailed")(hosts.length)
        : resume && net.labelKey === "networkTestNone" ? after.time : text(net.labelKey));
    }
    setText("network-test-when", net.running ? "" : formatClock(net.testedAt));
    // A failure of the earlier inputs does not describe the plan that is on the page now.
    const diag = net.running || net.passed || blockers.length || net.labelKey === "networkTestStale" ? null : test.diagnosis;
    const diagText = diag ? ((locale === "ko" && diag.remediation_ko) || diag.remediation || "") : "";
    // A port rule is not enough for an address that already accepts the TCP connection.
    const pastPort = net.evidence.some(fact => fact.required && ["tls-silent", "http-silent", "tls"].includes(fact.stage));
    const help = !resume ? text(net.recommended ? "networkTestHelpRecommended" : "networkTestHelpOptional")
      : net.passed ? after.passed(resume) : after.help(resume);
    setText("network-test-help", !net.canRun ? text("networkTestNeedsLive") : blockers.length ? text("networkTestBlocked")
      : resume && diag?.category === "network_channel_blocked" && !pastPort ? after.blocked : diagText || help);
    $("network-test-help").hidden = net.running || (net.passed && !resume);
    renderNetworkTestSteps(net.running ? test : null);
    const viewKey = JSON.stringify([locale, net.labelKey, checks]);
    if ($("network-test-list").dataset.key !== viewKey) {
      $("network-test-list").dataset.key = viewKey;
      renderNetworkChecks($("network-test-list"), checks);
      $("network-test-blocked").replaceChildren(...checks.filter(chk => !net.running && chk.status === "fail").map(chk => {
        const li = document.createElement("li"), name = document.createElement("strong"), detail = document.createElement("span");
        name.textContent = blockedHosts([chk])[0] || (locale === "ko" && chk.label_ko) || chk.label || chk.id;
        detail.textContent = (locale === "ko" && chk.detail_ko) || chk.detail || "";
        li.append(name, detail);
        return li;
      }));
    }
    $("network-test-blocked").hidden = !$("network-test-blocked").childElementCount;
    const report = blockers.length ? "" : networkTestReport(net, locale);
    $("network-test-evidence").hidden = !report;
    // An unchanged text is left alone, so that a refresh keeps the scroll position and the selection.
    if ($("network-test-evidence-text").textContent !== report) $("network-test-evidence-text").textContent = report;
    const tally = [["pass", "checkPass"], ["warn", "checkWarn"], ["fail", "checkFail"], ["unverified", "checkUnverified"]]
      .filter(([value]) => count(value) > 0).map(([value, name]) => `${text(name)} ${count(value)}`).join(" · ");
    const results = $("network-test-results");
    // Before the test, the failed preflight rows above are the whole result.
    results.hidden = checks.length === 0 || blockers.length > 0;
    // The rows open while they arrive, and afterwards only when nothing else on the page explains the result.
    if (results.dataset.state !== net.labelKey) {
      results.dataset.state = net.labelKey;
      results.open = net.running || net.labelKey === "networkTestUnverified";
    }
    setText("network-test-results-summary", `${text(net.running ? "networkTestResultsLive" : "networkTestResults")} (${tally})`);
    const commands = typeof diag?.handoff_commands === "string" ? diag.handoff_commands.trim() : "";
    const errorDetail = typeof diag?.error_detail === "string" && !hosts.length ? diag.error_detail.trim() : "";
    $("network-test-diagnosis").hidden = !commands && !errorDetail;
    $("network-test-error").hidden = !errorDetail;
    setText("network-test-error-code", errorDetail);
    $("network-test-handoff").hidden = !commands;
    setText("network-test-handoff-role", (locale === "ko" && diag?.handoff_role_ko) || diag?.handoff_role || text("failureHandoffTitle"));
    setText("network-test-handoff-code", commands);
    const asking = launchAsk === "test";
    $("network-test-ask").hidden = !asking;
    setText("network-test-confirm-text", text("networkTestAsk")(target.rg, target.sub));
    $("network-test-run").hidden = !net.canRun || net.running || blockers.length > 0 || asking;
    setText("network-test-run", launchPreparing === "test" ? text("dryRunLivePreparing") : test.result || test.job ? text("networkTestAgain") : resume ? after.run : text("networkTestRun"));
    // One filled button at a time: the open question has its own.
    $("network-test-run").classList.toggle("secondary", !testFirst || expired || Boolean(launchAsk));
    $("network-test-stop").hidden = !net.running;
    $("network-test-edit").hidden = blockers.length === 0;
    $("network-copy-blocked").hidden = hosts.length === 0;
    $("network-copy-firewall").hidden = !launchWhitelist || Boolean(resume) || net.running || net.passed || hosts.length > 0 || blockers.length > 0 || asking;
  }
  function isValidCidrListClient(raw) {
    const t = String(raw || "").trim();
    if (!t) return true;
    const parts = t.split(",").map(s => s.trim()).filter(Boolean);
    if (!parts.length || parts.length > 16) return false;
    return parts.every(p => {
      const m = /^(\d{1,3})\.(\d{1,3})\.(\d{1,3})\.(\d{1,3})\/(\d{1,2})$/.exec(p);
      if (!m) return false;
      const segs = m.slice(1, 6);
      if (segs.some(s => /^0\d/.test(s))) return false;
      const octs = segs.slice(0, 4).map(Number);
      const len = Number(segs[4]);
      if (octs.some(o => o > 255) || len < 1 || len > 32) return false;
      const ipInt = (((octs[0] << 24) >>> 0) | (octs[1] << 16) | (octs[2] << 8) | octs[3]) >>> 0;
      const mask = len === 32 ? 0xFFFFFFFF : ((0xFFFFFFFF << (32 - len)) >>> 0);
      if (((ipInt & mask) >>> 0) !== ipInt) return false;
      const isNonPublic = octs[0] === 0 || octs[0] === 10 || octs[0] === 127
        || (octs[0] === 100 && octs[1] >= 64 && octs[1] <= 127)
        || (octs[0] === 169 && octs[1] === 254)
        || (octs[0] === 172 && octs[1] >= 16 && octs[1] <= 31)
        || (octs[0] === 192 && octs[1] === 168)
        || octs[0] >= 224;
      return !isNonPublic;
    });
  }
  function isPrivateNetworkValidNow(runtimeVal) {
    const mode = getSelectedNetworkMode();
    if (mode === "public") return true;
    const cidrVal = ($("vnet-cidr")?.value || "").trim();
    if (runtimeVal === "aks" && cidrVal && isValidVnetCidr(cidrVal) && Number(cidrVal.split("/")[1]) > 24) {
      return false;
    }
    const dnsMode = $("private-dns-mode")?.value || "auto";
    if (dnsMode === "existing" && !isValidResourceGroup(($("private-dns-rg")?.value || "").trim())) {
      return false;
    }
    if (egressInputError(mode, getEgressInputs())) return false;
    if (acceptsAllowedCidrs()) {
      const cidrs = ($("console-allowed-cidrs")?.value || "").trim();
      if (cidrs && !isValidCidrListClient(cidrs)) return false;
    }
    return true;
  }
  function syncNetworkAccessUi() {
    const srvMode = status?.guided_profile?.network_access_mode || "public";
    if (!networkModeTouched) {
      const radio = qs(`input[name="network-access-mode"][value="${escapeAttrValue(srvMode)}"]`);
      if (radio) radio.checked = true;
      const dnsModeEl = $("private-dns-mode");
      if (dnsModeEl && document.activeElement !== dnsModeEl) {
        dnsModeEl.value = status?.guided_profile?.private_dns_mode || "auto";
      }
      const dnsRgInp = $("private-dns-rg");
      if (dnsRgInp && document.activeElement !== dnsRgInp) {
        dnsRgInp.value = status?.guided_profile?.private_dns_resource_group || "";
      }
      for (const [id, key] of [["egress-mode", "egress_mode"], ["hub-vnet-id", "hub_vnet_id"], ["egress-next-hop-ip", "egress_next_hop_ip"]]) {
        if ($(id) && document.activeElement !== $(id)) $(id).value = status?.guided_profile?.[key] || "";
      }
      // An automatic name that the server returns stays automatic, so it still follows a new VNet name.
      const srv = status?.guided_profile || {};
      const srvAuto = autoPeeringNamesFor(srv.effective_vnet_name || srv.vnet_name, srv.hub_vnet_id);
      for (const side of ["hub", "fdai"]) {
        const input = $(`${side}-peering-name`);
        const name = srv[`${side}_peering_name`] || "";
        if (input && document.activeElement !== input) {
          input.value = name === srvAuto[side] && !["working", "review"].includes(status?.phase) ? "" : name;
        }
      }
      const cidrsInp = $("console-allowed-cidrs");
      if (cidrsInp && document.activeElement !== cidrsInp) {
        const srvCidrs = allowedCidrsDiscarded ? "" : (status?.guided_profile?.console_allowed_cidrs || "").trim();
        if (srvCidrs) {
          cidrsInp.value = srvCidrs;
          preservedConsoleAllowedCidrs = srvCidrs;
        } else if (preservedConsoleAllowedCidrs) {
          cidrsInp.value = preservedConsoleAllowedCidrs;
        } else if (!cidrsInp.value) {
          cidrsInp.value = "";
        }
      }
    }
    const mode = getSelectedNetworkMode();
    qsa(".net-card").forEach(card => {
      const input = card.querySelector('input[type="radio"]');
      card.classList.toggle("is-selected", Boolean(input?.checked));
    });
    const isPrivate = mode !== "public";
    const panel = $("private-network-options");
    if (panel) panel.hidden = !isPrivate;
    syncVnetDisclosure();
    const notice = $("private-network-notice");
    if (notice) {
      const key = mode === "full-private" ? "privateNetFullNotice" : "privateNetBackendsNotice";
      notice.dataset.i18n = key;
      notice.textContent = text(key);
    }
    const dnsMode = $("private-dns-mode")?.value || "auto";
    if ($("private-dns-rg-field")) $("private-dns-rg-field").hidden = !isPrivate || dnsMode !== "existing";
    if ($("console-allowed-cidrs-field")) $("console-allowed-cidrs-field").hidden = !acceptsAllowedCidrs();
    syncPeeringNames();
    const egress = getEgressInputs();
    const egressMode = egress.egress_mode;
    if ($("hub-vnet-id-field")) $("hub-vnet-id-field").hidden = egressMode !== "udr" && egressMode !== "nat";
    if ($("egress-next-hop-field")) $("egress-next-hop-field").hidden = egressMode !== "udr";
    for (const side of ["hub", "fdai"]) {
      if (!$(`${side}-peering-name`)) continue;
      $(`${side}-peering-name-field`).hidden = !egress.hub_vnet_id;
      $(`${side}-peering-name`).setAttribute("aria-invalid", String(!isPeeringName(egress[`${side}_peering_name`])));
    }
    const helpKey = { udr: "egressHelpUdr", nat: "egressHelpNat", existing: "egressHelpExisting" }[egressMode] || "egressHelpNone";
    setText("egress-mode-help", text(helpKey));
    for (const [id, key] of [["hub-vnet-id-label", "hubVnetIdLabel"], ["hub-vnet-picker-label", "hubVnetLabel"]]) {
      if (!$(id)) continue;
      $(id).dataset.i18n = egressMode === "nat" ? `${key}Optional` : key;
      setText(id, text($(id).dataset.i18n));
    }
    syncHubPickers();
    syncPeeringPicker(egress.hub_vnet_id);
    syncSubnetPickers();
    const egressErr = egressInputError(mode, egress);
    if ($("hub-vnet-id")) $("hub-vnet-id").setAttribute("aria-invalid", String(egressErr === "invalidHubVnetId"));
    if ($("egress-next-hop-ip")) $("egress-next-hop-ip").setAttribute("aria-invalid", String(egressErr === "invalidEgressNextHop"));
    syncNetworkCheckUi();
    const dnsRgEl = $("private-dns-rg");
    const cidrsEl = $("console-allowed-cidrs");
    const errEl = $("private-net-error");
    const dnsRgVal = (dnsRgEl?.value || "").trim();
    const cidrsVal = (cidrsEl?.value || "").trim();
    const dnsRgInvalid = isPrivate && dnsMode === "existing" && (!dnsRgVal || !isValidResourceGroup(dnsRgVal));
    const cidrsInvalid = acceptsAllowedCidrs() && Boolean(cidrsVal) && !isValidCidrListClient(cidrsVal);
    if (dnsRgEl) dnsRgEl.setAttribute("aria-invalid", dnsRgInvalid ? "true" : "false");
    if (cidrsEl) cidrsEl.setAttribute("aria-invalid", cidrsInvalid ? "true" : "false");
    if (errEl) {
      if (dnsRgInvalid && (dnsRgVal || networkModeTouched)) {
        errEl.hidden = false;
        errEl.textContent = text("invalidPrivateDnsRg");
      } else if (cidrsInvalid) {
        errEl.hidden = false;
        errEl.textContent = text("invalidAllowedCidrs");
      } else if (egressErr && networkModeTouched) {
        errEl.hidden = false;
        errEl.textContent = text(egressErr);
      } else {
        errEl.hidden = true;
        errEl.textContent = "";
      }
    }
  }
  const UNHYPHENATED_KEYS = new Set(["acr", "storage_account", "aks_nodepool"]);
  const GLOBAL_UNIQUE_KEYS = new Set(["acr", "storage_account", "key_vault", "postgres"]);
  function syncNamingFromServer() {
    const srv = selectedTargetNames()?.naming;
    if (!srv || namingTouched || namingSyncedFromServer) return;
    const hasTemplates = Boolean(srv.templates && Object.keys(srv.templates).length);
    const active = srv.mode === "custom" || hasTemplates || Boolean(
      srv.org_code || (srv.system_code && srv.system_code !== "fdai") || srv.system_short || srv.env_code || srv.prefix || srv.postfix ||
      srv.workload_code || srv.mgmt_code || srv.zone_code ||
      (srv.type_codes && Object.keys(srv.type_codes).length) ||
      (srv.overrides && Object.keys(srv.overrides).length)
    );
    if (!active) return;
    namingSyncedFromServer = true;
    const modeRadio = qs(`input[name="naming-mode"][value="${srv.mode === "custom" ? "custom" : "caf"}"]`);
    if (modeRadio) modeRadio.checked = true;
    namingPresetState = hasTemplates ? "template" : (srv.mode === "custom" ? "org" : "caf");
    if ($("naming-org")) $("naming-org").value = srv.org_code || "";
    if ($("naming-system")) $("naming-system").value = srv.system_code || "fdai";
    if ($("naming-system-short")) $("naming-system-short").value = srv.system_short || "";
    if ($("naming-env")) $("naming-env").value = srv.env_code || "";
    if ($("naming-workload")) $("naming-workload").value = srv.workload_code || "";
    if ($("naming-mgmt")) $("naming-mgmt").value = srv.mgmt_code || "";
    if ($("naming-zone")) $("naming-zone").value = srv.zone_code || "";
    if ($("naming-prefix")) $("naming-prefix").value = srv.prefix || "";
    if ($("naming-postfix")) $("naming-postfix").value = srv.postfix || "";
    if ($("naming-delimiter")) $("naming-delimiter").value = typeof srv.delimiter === "string" ? srv.delimiter : "-";
    if (srv.type_codes && typeof srv.type_codes === "object") {
      for (const [k, v] of Object.entries(srv.type_codes)) {
        const el = qs(`input[data-tc="${escapeAttrValue(k)}"]`);
        if (el && v) el.value = v;
      }
    }
    if (srv.templates && typeof srv.templates === "object") {
      for (const [k, v] of Object.entries(srv.templates)) {
        const el = qs(`input[data-tpl="${escapeAttrValue(k)}"]`);
        if (el && typeof v === "string") el.value = v;
      }
    }
    if (srv.overrides && typeof srv.overrides === "object") {
      for (const [k, v] of Object.entries(srv.overrides)) {
        if (v) namingOverrides[k] = String(v);
      }
    }
    if ($("naming-disclosure") && status.guided_profile.names_restored !== true) $("naming-disclosure").open = true;
  }
  function isValidNamingToken(raw, maxLen, allowHyphen) {
    const t = String(raw || "").trim().toLowerCase();
    if (!t) return true;
    if (t.length > maxLen || t.startsWith("-") || t.endsWith("-") || t.includes("--")) return false;
    return allowHyphen ? /^[a-z0-9-]+$/.test(t) : /^[a-z0-9]+$/.test(t);
  }
  function validateArmNameForKey(key, raw) {
    const t = String(raw || "").trim();
    if (!t) return false;
    switch (key) {
      case "resource_group": case "aks_node_rg": return isValidResourceGroup(t);
      case "acr": return /^[a-z0-9]{5,50}$/.test(t);
      case "storage_account": return /^[a-z0-9]{3,24}$/.test(t);
      case "storage_share":
        return t.length >= 3 && t.length <= 63 && !t.includes("--") && /^[a-z0-9]([a-z0-9-]*[a-z0-9])?$/.test(t);
      case "aca_env": case "ca_console": case "ca_operator": case "ca_core": case "ca_postgres": case "caj_pg_migrate":
        return t.length >= 2 && t.length <= 32 && !t.includes("--") && /^[a-z][a-z0-9-]*[a-z0-9]$/.test(t);
      case "log_analytics":
        return t.length >= 4 && t.length <= 63 && /^[A-Za-z0-9][A-Za-z0-9-]*[A-Za-z0-9]$/.test(t);
      case "postgres":
        return t.length >= 3 && t.length <= 63 && /^[a-z0-9][a-z0-9-]*[a-z0-9]$/.test(t);
      case "aks_cluster":
        return t.length >= 1 && t.length <= 63 && /^[A-Za-z0-9]([A-Za-z0-9_-]{0,61}[A-Za-z0-9])?$/.test(t);
      case "aks_nodepool":
        return /^[a-z][a-z0-9]{0,11}$/.test(t);
      case "key_vault":
        return /^[A-Za-z](?!.*--)[A-Za-z0-9-]{1,22}[A-Za-z0-9]$/.test(t);
      case "ai_account":
        return /^[a-z0-9][a-z0-9-]{1,54}[a-z0-9]$/.test(t);
      case "vnet": case "pe_file": case "pe_acr": case "pe_key_vault": case "pe_ai": case "pe_postgres":
        return t.length >= (key === "vnet" ? 1 : 2) && t.length <= 64 && /^[A-Za-z0-9]([A-Za-z0-9._-]{0,62}[A-Za-z0-9])?$/.test(t);
      case "subnet_aca": case "subnet_pe": case "subnet_aks": case "subnet_probe": case "pe_file_psc": case "pe_acr_psc": case "pe_key_vault_psc": case "pe_postgres_psc": case "private_dns_link": case "dns_link_acr": case "dns_link_key_vault": case "dns_link_postgres":
        return t.length >= 1 && t.length <= 80 && /^[A-Za-z0-9]([A-Za-z0-9._-]{0,78}[A-Za-z0-9])?$/.test(t);
      case "uami_console": case "uami_core":
        return t.length >= 3 && t.length <= 128 && /^[A-Za-z0-9][A-Za-z0-9_-]{2,127}$/.test(t);
      case "entra_app":
        return t.length >= 1 && t.length <= 120;
      default: return true;
    }
  }
  function readNamingConfigFromUi() {
    const mode = qs('input[name="naming-mode"]:checked')?.value === "custom" ? "custom" : "caf";
    const org_code = ($("naming-org")?.value || "").trim().toLowerCase();
    const system_code = ($("naming-system")?.value || "").trim().toLowerCase();
    const system_short = ($("naming-system-short")?.value || "").trim().toLowerCase();
    const env_code = ($("naming-env")?.value || "").trim().toLowerCase();
    const workload_code = ($("naming-workload")?.value || "").trim().toLowerCase();
    const mgmt_code = ($("naming-mgmt")?.value || "").trim().toLowerCase();
    const zone_code = ($("naming-zone")?.value || "").trim().toLowerCase();
    const prefix = ($("naming-prefix")?.value || "").trim().toLowerCase();
    const postfix = ($("naming-postfix")?.value || "").trim().toLowerCase();
    const delimiter = $("naming-delimiter") ? $("naming-delimiter").value : "-";
    const type_codes = {};
    qsa("input[data-tc]").forEach(el => {
      const k = el.getAttribute("data-tc");
      const v = el.value.trim().toLowerCase();
      if (k && v && v !== DEFAULT_TYPE_CODES[k]) type_codes[k] = v;
    });
    const templates = {};
    qsa("input[data-tpl]").forEach(el => {
      const k = el.getAttribute("data-tpl");
      const v = el.value.trim();
      if (k && v) templates[k] = v;
    });
    const overrides = {};
    for (const [k, v] of Object.entries(namingOverrides)) {
      if (v && String(v).trim()) overrides[k] = String(v).trim();
    }
    return {
      mode, org_code, system_code, system_short, env_code, workload_code,
      mgmt_code, zone_code, prefix, postfix, delimiter, type_codes, templates, overrides,
    };
  }
  function regionShortClient(region) {
    const map = {
      australiaeast: "aue", australiacentral: "auc", australiacentral2: "auc2", australiasoutheast: "ause",
      austriaeast: "ate", belgiumcentral: "bec", brazilsouth: "brs", brazilsoutheast: "brse",
      canadacentral: "cac", canadaeast: "cae", centralindia: "cin", centralus: "cus",
      chilecentral: "clc", eastasia: "ea", eastus: "eus", eastus2: "eus2",
      francecentral: "frc", francesouth: "frs", germanynorth: "gn", germanywestcentral: "gwc",
      indonesiacentral: "idc", israelcentral: "ilc", italynorth: "itn", japaneast: "jpe",
      japanwest: "jpw", koreacentral: "krc", koreasouth: "krs", malaysiawest: "myw",
      mexicocentral: "mxc", newzealandnorth: "nzn", northcentralus: "ncus", northeurope: "neu",
      norwayeast: "nwe", norwaywest: "nww", polandcentral: "plc", qatarcentral: "qac",
      southafricanorth: "san", southafricawest: "saw", southcentralus: "scus", southeastasia: "sea",
      southindia: "sin", spaincentral: "spc", swedencentral: "swc", switzerlandnorth: "swn",
      switzerlandwest: "sww", taiwannorth: "twn", uaecentral: "uac", uaenorth: "uan",
      uksouth: "uks", ukwest: "ukw", westcentralus: "wcus", westeurope: "weu",
      westindia: "win", westus: "wus", westus2: "wus2", westus3: "wus3",
    };
    const r = String(region || "koreacentral").trim().toLowerCase();
    return map[r] || "";
  }
  function composeDelimited(parts, delim) {
    const d = delim === "_" ? "_" : (delim === "" ? "" : "-");
    const cleaned = parts.map(p => String(p || "").trim().replace(/^[-_]+|[-_]+$/g, "")).filter(Boolean);
    let out = cleaned.join(d);
    if (d) {
      const re = new RegExp(`\\${d}{2,}`, "g");
      out = out.replace(re, d).replace(new RegExp(`^\\${d}+|\\${d}+$`, "g"), "");
    }
    return out;
  }
  function composeAlnum(parts) {
    return parts.join("").toLowerCase().replace(/[^a-z0-9]/g, "");
  }
  function renderNamingTemplateClient(tpl, ctx, alnumOnly, delim) {
    const replaced = String(tpl || "").replace(/\{([a-z_]+)\}/g, (_, tok) => ctx[tok] ?? "");
    if (alnumOnly) return replaced.toLowerCase().replace(/[^a-z0-9]/g, "");
    const d = delim === "_" ? "_" : (delim === "" ? "" : "-");
    let out = replaced.toLowerCase();
    if (d) {
      out = out.replace(/[-_]{2,}/g, d).replace(/^[-_]+|[-_]+$/g, "");
    } else {
      out = out.replace(/[-_]+/g, "");
    }
    return out;
  }
  function hasCustomPatternInputs(cfg) {
    return cfg.mode === "custom" || Boolean(
      cfg.org_code || cfg.system_short || cfg.env_code || cfg.prefix || cfg.postfix ||
      cfg.workload_code || cfg.mgmt_code || cfg.zone_code ||
      Object.keys(cfg.type_codes).length || Object.keys(cfg.templates).length
    );
  }
  function computeClientPlannedResources(runtimeVal, dbPlacement, regionVal) {
    const cfg = readNamingConfigFromUi();
    const isCustom = hasCustomPatternInputs(cfg);
    const sys = cfg.system_code || "fdai";
    const sysShort = cfg.system_short || sys.slice(0, 1) || "f";
    const delim = cfg.delimiter === "_" ? "_" : (cfg.delimiter === "" ? "" : "-");
    const tc = k => (cfg.type_codes[k] || DEFAULT_TYPE_CODES[k] || k);
    const rtSlug = runtimeVal === "container-apps" ? "aca" : "aks";
    const regShort = regionShortClient(regionVal);
    const isAca = runtimeVal === "container-apps";
    const isSelfPg = dbPlacement !== "postgres-flex";
    const subHash = (() => {
      const srvDef = status?.guided_profile?.default_resource_group || "";
      const m = srvDef.match(/-([a-f0-9]{6})$/);
      return m ? m[1] : "";
    })();
    const buildFor = (resKey, category, typeKind, role, defZone, index, alnumOnly) => {
      const zone = (cfg.zone_code && (category === "subnet" || cfg.templates[resKey] || cfg.templates[category] || cfg.templates.default))
        ? cfg.zone_code
        : (category === "subnet" ? defZone : "");
      const ctx = {
        prefix: cfg.prefix, org: cfg.org_code, system: sys, system_short: sysShort,
        env: cfg.env_code, region: regShort, type: tc(typeKind), role,
        workload: cfg.workload_code, mgmt: cfg.mgmt_code, zone, index,
        uniq: subHash, postfix: cfg.postfix,
      };
      const customTpl = cfg.templates[resKey] || cfg.templates[typeKind] || cfg.templates[category] || (alnumOnly ? cfg.templates.alphanumeric : cfg.templates.default);
      if (customTpl) return renderNamingTemplateClient(customTpl, ctx, alnumOnly, delim);
      if (alnumOnly) {
        return composeAlnum([ctx.prefix, ctx.org, ctx.system, ctx.env, ctx.workload, ctx.type, ctx.role, ctx.mgmt, ctx.postfix]);
      }
      const effZone = category === "subnet" ? zone : (cfg.zone_code || "");
      return composeDelimited([ctx.prefix, ctx.org, ctx.system, ctx.type, ctx.role, ctx.env, ctx.workload, ctx.mgmt, effZone, ctx.postfix], delim);
    };
    const srvCustomRg = serverCustomResourceGroup();
    const explicitRg = rgManuallyEdited ? ($("resource-group")?.value || "").trim() : srvCustomRg;
    const explicitVnet = submittedVnetName();
    const explicitCidr = ($("vnet-cidr")?.value || "").trim();
    const netMode = getSelectedNetworkMode();
    const isPrivate = netMode !== "public";
    const hasVnet = isPrivate || !isAca || isSelfPg || Boolean(explicitVnet || explicitCidr || cfg.overrides.vnet);
    const row = (key, category, resource_type, label, label_ko, cafName, patName, extraOv) => {
      const ov = (extraOv && extraOv.trim()) || cfg.overrides[key] || "";
      const ruleName = shortenResourceName(isCustom ? patName : cafName, MAX_LEN_BY_KEY[key] || 64, !UNHYPHENATED_KEYS.has(key));
      const name = ov || ruleName;
      const source = ov ? "override" : (isCustom ? "pattern" : "caf");
      return {
        key, category, resource_type, label, label_ko, name, source, rule_name: ruleName,
        max_len: MAX_LEN_BY_KEY[key] || 64,
        global_unique: GLOBAL_UNIQUE_KEYS.has(key),
        valid: validateArmNameForKey(key, name),
      };
    };
    const out = [];
    out.push(row("resource_group", "foundation", "Microsoft.Resources/resourceGroups", "Resource group", "리소스 그룹", computeDefaultResourceGroup(runtimeVal, regionVal), buildFor("resource_group", "default", "rg", "", "", "", false), explicitRg));
    const acrRow = row("acr", "alphanumeric", "Microsoft.ContainerRegistry/registries", isPrivate ? "Container Registry (ACR Premium)" : "Container Registry (ACR)", isPrivate ? "컨테이너 레지스트리 (ACR Premium)" : "컨테이너 레지스트리 (ACR)", subHash ? `crfdaiconsole${subHash}` : "crfdaiconsole", buildFor("acr", "alphanumeric", "acr", "", "", "", true));
    out.push(acrRow);
    let resolvedVnet = `vnet-fdai-${rtSlug}-${regShort}`;
    if (hasVnet) {
      const vr = row("vnet", "network", "Microsoft.Network/virtualNetworks", "Virtual Network (VNet)", "가상 네트워크 (VNet)", `vnet-fdai-${rtSlug}-${regShort}`, buildFor("vnet", "default", "vnet", "", "", "", false), explicitVnet);
      resolvedVnet = vr.name;
      out.push(vr);
      if (isAca) {
        out.push(row("subnet_aca", "subnet", "Microsoft.Network/virtualNetworks/subnets", "ACA infrastructure subnet", "ACA 인프라 서브넷", "snet-fdai-aca", buildFor("subnet_aca", "subnet", "subnet", "app", "pri", "", false)));
        if (isSelfPg || isPrivate) out.push(row("subnet_pe", "subnet", "Microsoft.Network/virtualNetworks/subnets", "Private Endpoint subnet", "Private Endpoint 서브넷", "snet-fdai-pe", buildFor("subnet_pe", "subnet", "subnet", "pe", "pri", "", false)));
      } else {
        out.push(row("subnet_aks", "subnet", "Microsoft.Network/virtualNetworks/subnets", "AKS node subnet", "AKS 노드 서브넷", "snet-fdai-aks", buildFor("subnet_aks", "subnet", "subnet", "aks", "pri", "", false)));
        if (isPrivate) out.push(row("subnet_pe", "subnet", "Microsoft.Network/virtualNetworks/subnets", "Private Endpoint subnet", "Private Endpoint 서브넷", "snet-fdai-pe", buildFor("subnet_pe", "subnet", "subnet", "pe", "pri", "", false)));
      }
    }
    if (isPrivate) {
      out.push(row("subnet_probe", "subnet", "Microsoft.Network/virtualNetworks/subnets", "Outbound test subnet (temporary)", "아웃바운드 시험 서브넷 (임시)", "snet-fdai-probe", buildFor("subnet_probe", "subnet", "subnet", "probe", "pri", "", false)));
      out.push(row("pe_acr", "network", "Microsoft.Network/privateEndpoints", "ACR Private Endpoint", "ACR Private Endpoint", `pep-${acrRow.name}-acr`, buildFor("pe_acr", "default", "pe", "acr", "", "", false)));
      out.push(row("pe_acr_psc", "network", "Microsoft.Network/privateEndpoints/privateLinkServiceConnections", "ACR Private Service Connection", "ACR Private Service 연결", `psc-${acrRow.name}-acr`, buildFor("pe_acr_psc", "default", "psc", "acr", "", "", false)));
      out.push(row("dns_link_acr", "network", "Microsoft.Network/privateDnsZones/virtualNetworkLinks", "ACR Private DNS VNet Link", "ACR Private DNS VNet 링크", `link-${resolvedVnet}-acr`, buildFor("dns_link_acr", "default", "dnslink", "acr", "", "", false)));
    }
    const kvRow = row("key_vault", "foundation", "Microsoft.KeyVault/vaults", "Key Vault", "Key Vault", `kv-fdai-${regShort}${subHash ? `-${subHash}` : ""}`, buildFor("key_vault", "default", "kv", "", "", "", false));
    out.push(kvRow);
    if (isPrivate) {
      out.push(row("pe_key_vault", "network", "Microsoft.Network/privateEndpoints", "Key Vault Private Endpoint", "Key Vault Private Endpoint", `pep-${kvRow.name}-kv`, buildFor("pe_key_vault", "default", "pe", "kv", "", "", false)));
      out.push(row("pe_key_vault_psc", "network", "Microsoft.Network/privateEndpoints/privateLinkServiceConnections", "Key Vault Private Service Connection", "Key Vault Private Service 연결", `psc-${kvRow.name}-kv`, buildFor("pe_key_vault_psc", "default", "psc", "kv", "", "", false)));
      out.push(row("dns_link_key_vault", "network", "Microsoft.Network/privateDnsZones/virtualNetworkLinks", "Key Vault Private DNS VNet Link", "Key Vault Private DNS VNet 링크", `link-${resolvedVnet}-kv`, buildFor("dns_link_key_vault", "default", "dnslink", "kv", "", "", false)));
    }
    if (getAiModelInput() === "auto") {
      const aiRow = row("ai_account", "foundation", "Microsoft.CognitiveServices/accounts", "Azure OpenAI account (only if no usable one exists)", "Azure OpenAI 계정 (쓸 수 있는 계정이 없을 때만)", `oai-fdai-${regShort}${subHash ? `-${subHash}` : ""}`, buildFor("ai_account", "default", "oai", "", "", "", false));
      out.push(aiRow);
      if (isPrivate) out.push(row("pe_ai", "network", "Microsoft.Network/privateEndpoints", "Azure OpenAI Private Endpoint", "Azure OpenAI Private Endpoint", `pep-${aiRow.name}-ai`, buildFor("pe_ai", "default", "pe", "ai", "", "", false)));
    }
    out.push(row("log_analytics", "observability", "Microsoft.OperationalInsights/workspaces", "Log Analytics Workspace", "Log Analytics 작업 영역", `log-fdai-console-${regShort}`, buildFor("log_analytics", "default", "law", "", "", "", false)));
    out.push(row("app_insights", "observability", "Microsoft.Insights/components", "Application Insights", "Application Insights", `appi-fdai-console-${regShort}`, buildFor("app_insights", "default", "appi", "", "", "", false)));
    if (isAca) {
      out.push(row("aca_env", "aca", "Microsoft.App/managedEnvironments", "Container Apps Environment", "Container Apps 환경", `cae-fdai-console-${regShort}`, buildFor("aca_env", "container_app", "cae", "", "", "", false)));
      out.push(row("ca_console", "aca", "Microsoft.App/containerApps", "Console web app", "콘솔 웹 앱", "ca-fdai-console-v1", buildFor("ca_console", "container_app", "ca", "web", "", "1", false)));
      out.push(row("ca_operator", "aca", "Microsoft.App/containerApps", "Operator API service app", "오퍼레이터 API 서비스 앱", "ca-fdai-operator-api", buildFor("ca_operator", "container_app", "ca", "ops", "", "1", false)));
      out.push(row("ca_core", "aca", "Microsoft.App/containerApps", "Core control-plane app", "코어 컨트롤플레인 앱", "ca-fdai-core", buildFor("ca_core", "container_app", "ca", "core", "", "1", false)));
      if (isSelfPg) {
        out.push(row("ca_postgres", "aca", "Microsoft.App/containerApps", "Self-hosted PostgreSQL app", "자체 호스팅 PostgreSQL 앱", "ca-fdai-postgres", buildFor("ca_postgres", "container_app", "ca", "pg", "", "1", false)));
        out.push(row("caj_pg_migrate", "aca", "Microsoft.App/jobs", "PostgreSQL migration job", "PostgreSQL 마이그레이션 Job", "caj-fdai-pg-migrate", buildFor("caj_pg_migrate", "container_app", "caj", "mig", "", "", false)));
        const sa = row("storage_account", "alphanumeric", "Microsoft.Storage/storageAccounts", "NFS Storage Account", "NFS 스토리지 계정", subHash ? `stfdaipgnfs${subHash}` : "stfdaipgnfs", buildFor("storage_account", "alphanumeric", "storage", "", "", "", true));
        out.push(sa);
        out.push(row("storage_share", "storage", "Microsoft.Storage/storageAccounts/fileServices/shares", "NFS File Share", "NFS 파일 공유", "fdai-pgdata", buildFor("storage_share", "default", "share", "pgdata", "", "", false)));
        out.push(row("pe_file", "network", "Microsoft.Network/privateEndpoints", "Storage Private Endpoint", "스토리지 Private Endpoint", `pep-${sa.name}-file`, buildFor("pe_file", "default", "pe", "file", "", "", false)));
        out.push(row("pe_file_psc", "network", "Microsoft.Network/privateEndpoints/privateLinkServiceConnections", "Storage Private Service Connection", "스토리지 Private Service 연결", `psc-${sa.name}-file`, buildFor("pe_file_psc", "default", "psc", "file", "", "", false)));
        out.push(row("private_dns_link", "network", "Microsoft.Network/privateDnsZones/virtualNetworkLinks", "Private DNS VNet Link", "Private DNS VNet 링크", `link-${resolvedVnet}`, buildFor("private_dns_link", "default", "dnslink", "file", "", "", false)));
      } else if (isPrivate) {
        out.push(row("caj_pg_migrate", "aca", "Microsoft.App/jobs", "PostgreSQL VNet migration job", "PostgreSQL VNet 마이그레이션 Job", "caj-fdai-pg-migrate", buildFor("caj_pg_migrate", "container_app", "caj", "mig", "", "", false)));
      }
    } else {
      out.push(row("aks_cluster", "aks", "Microsoft.ContainerService/managedClusters", "AKS cluster", "AKS 클러스터", subHash ? `aks-fdai-console-${regShort}-${subHash}` : `aks-fdai-console-${regShort}`, buildFor("aks_cluster", "default", "aks", "", "", "", false)));
      out.push(row("aks_node_rg", "aks", "Microsoft.Resources/resourceGroups", "AKS managed node resource group", "AKS 노드 리소스 그룹", subHash ? `rg-fdai-aks-nodes-${regShort}-${subHash}` : `rg-fdai-aks-nodes-${regShort}`, buildFor("aks_node_rg", "default", "aksnode", "node", "", "", false)));
      let npPat = cfg.templates.aks_nodepool ? buildFor("aks_nodepool", "alphanumeric", "aks", "np", "", "1", true) : composeAlnum(["np", sys]).slice(0, 12);
      if (!/^[a-z]/.test(npPat)) npPat = "nodepool1";
      out.push(row("aks_nodepool", "aks", "Microsoft.ContainerService/managedClusters/agentPools", "AKS system node pool", "AKS 시스템 노드 풀", "nodepool1", npPat));
    }
    if (!isSelfPg) {
      const pgRow = row("postgres", "database", "Microsoft.DBforPostgreSQL/flexibleServers", "PostgreSQL Flexible Server", "PostgreSQL Flexible Server", subHash ? `psql-fdai-console-${regShort}-${subHash}` : `psql-fdai-console-${regShort}`, buildFor("postgres", "default", "postgres", "", "", "", false));
      out.push(pgRow);
      if (isPrivate) {
        out.push(row("pe_postgres", "network", "Microsoft.Network/privateEndpoints", "PostgreSQL Private Endpoint", "PostgreSQL Private Endpoint", `pep-${pgRow.name}-pg`, buildFor("pe_postgres", "default", "pe", "pg", "", "", false)));
        out.push(row("pe_postgres_psc", "network", "Microsoft.Network/privateEndpoints/privateLinkServiceConnections", "PostgreSQL Private Service Connection", "PostgreSQL Private Service 연결", `psc-${pgRow.name}-pg`, buildFor("pe_postgres_psc", "default", "psc", "pg", "", "", false)));
        out.push(row("dns_link_postgres", "network", "Microsoft.Network/privateDnsZones/virtualNetworkLinks", "PostgreSQL Private DNS VNet Link", "PostgreSQL Private DNS VNet 링크", `link-${resolvedVnet}-pg`, buildFor("dns_link_postgres", "default", "dnslink", "pg", "", "", false)));
      }
    }
    out.push(row("uami_console", "identity", "Microsoft.ManagedIdentity/userAssignedIdentities", "Console Managed Identity", "콘솔 관리 ID", `id-fdai-console-${regShort}`, buildFor("uami_console", "default", "uami", "console", "", "", false)));
    out.push(row("uami_operator", "identity", "Microsoft.ManagedIdentity/userAssignedIdentities", "Operator API Managed Identity", "오퍼레이터 API 관리 ID", `id-fdai-operator-api-${regShort}`, buildFor("uami_operator", "default", "uami", "operator", "", "", false)));
    out.push(row("uami_core", "identity", "Microsoft.ManagedIdentity/userAssignedIdentities", "Core Observer Managed Identity", "코어 관찰자 관리 ID", `id-fdai-core-observer-${regShort}`, buildFor("uami_core", "default", "uami", "core", "", "", false)));
    out.push(row("entra_app", "identity", "Microsoft.Graph/applications", "Entra ID App Registration", "Entra ID 앱 등록", subHash ? `fdai-console-${rtSlug}-${subHash}` : `fdai-console-${rtSlug}`, buildFor("entra_app", "default", "entra", "console", "", "", false)));
    const seen = Object.create(null);
    for (const r of out) {
      const g = r.resource_type || r.key;
      const low = String(r.name || "").toLowerCase();
      if (!seen[g]) seen[g] = new Set();
      if (seen[g].has(low)) { r.valid = false; r.duplicate = true; r.error = "duplicate_resource_name"; }
      else seen[g].add(low);
    }
    return out;
  }
  function isNamingValidNow() {
    const cfg = readNamingConfigFromUi();
    const tokensOk =
      isValidNamingToken(cfg.org_code, 12, false) &&
      isValidNamingToken(cfg.system_code, 12, false) &&
      isValidNamingToken(cfg.system_short, 6, false) &&
      isValidNamingToken(cfg.env_code, 8, false) &&
      isValidNamingToken(cfg.workload_code, 12, false) &&
      isValidNamingToken(cfg.mgmt_code, 12, false) &&
      isValidNamingToken(cfg.zone_code, 8, false) &&
      isValidNamingToken(cfg.prefix, 16, true) &&
      isValidNamingToken(cfg.postfix, 16, true) &&
      Object.values(cfg.type_codes).every(v => isValidNamingToken(v, 10, false));
    if (!tokensOk) return false;
    const rt = qs('input[name="runtime-platform"]:checked')?.value || "container-apps";
    const dbMode = qs('input[name="database-mode"]:checked')?.value || defaultDbModeForRuntime(rt);
    const dbPlacement = dbMode === "self-hosted" ? (rt === "container-apps" ? "postgres-aca" : "postgres-aks") : "postgres-flex";
    const reg = resolveActiveRegion();
    return computeClientPlannedResources(rt, dbPlacement, reg).every(r => r.valid);
  }
  // Names that must be unique in all of Azure. Azure is asked after the operator stops typing.
  let globalNames = { key: "", state: "", rows: [] };
  let globalNamesTimer = null;
  let globalNamesTimerKey = "";
  let globalNamesLookup = null;
  const isBlockedName = row => row?.state === "taken" || row?.state === "refused";
  function globalNamesInput(rows) {
    const group = rows.find(r => r.key === "resource_group")?.name || "";
    const names = Object.fromEntries(rows.filter(r => GLOBAL_UNIQUE_KEYS.has(r.key) && r.valid).map(r => [r.key, r.name]));
    const body = { resource_group: group, region: resolveActiveRegion(), names };
    return { key: JSON.stringify([targetSubscription()?.id || "", body]), body };
  }
  function plannedRowsNow() {
    const rt = qs('input[name="runtime-platform"]:checked')?.value || "container-apps";
    const dbMode = qs('input[name="database-mode"]:checked')?.value || defaultDbModeForRuntime(rt);
    const dbPlacement = dbMode === "self-hosted" ? (rt === "container-apps" ? "postgres-aca" : "postgres-aks") : "postgres-flex";
    return computeClientPlannedResources(rt, dbPlacement, resolveActiveRegion());
  }
  function readGlobalNames(input) {
    if (globalNames.key === input.key) return globalNamesLookup;
    globalNames = { key: input.key, state: "checking", rows: [] };
    const lookup = request("naming/availability", input.body, 90000).catch(() => null).then(found => {
      if (globalNames.key !== input.key) return;
      const rows = Array.isArray(found?.names) ? found.names.filter(r => typeof r?.key === "string") : [];
      globalNames = { key: input.key, state: rows.length ? "done" : "failed", rows };
      globalNamesLookup = null;
      syncGlobalNamesUi();
    });
    globalNamesLookup = lookup;
    syncGlobalNamesUi();
    return lookup;
  }
  function scheduleGlobalNames(rows) {
    if (!connected || destroyed || !targetSubscription()?.id || !$("global-names")) return;
    const input = globalNamesInput(rows);
    if (globalNames.key === input.key || globalNamesTimerKey === input.key || !$("org-prefix-card").getClientRects().length) return;
    globalNamesTimerKey = input.key;
    clearTimeout(globalNamesTimer);
    globalNamesTimer = setTimeout(() => {
      globalNamesTimerKey = "";
      if (!destroyed) readGlobalNames(globalNamesInput(plannedRowsNow()));
    }, globalNames.key ? 900 : 200);
  }
  /** Names that Azure refuses for the current input. An answer that does not arrive in time stops nothing. */
  async function settleGlobalNames() {
    clearTimeout(globalNamesTimer);
    globalNamesTimerKey = "";
    const input = globalNamesInput(plannedRowsNow());
    // The operator may have freed a name in Azure since the last answer.
    if (globalNames.key === input.key && globalNames.rows.some(isBlockedName)) {
      globalNames = { key: "", state: "", rows: [] };
      input.body.renew = true;
    }
    const wait = new Promise(done => { setTimeout(done, 15000); });
    await Promise.race([readGlobalNames(input), wait]);
    return globalNames.key === input.key ? globalNames.rows.filter(isBlockedName) : [];
  }
  function syncGlobalNamesUi() {
    const box = $("global-names");
    if (!box) return;
    const rows = plannedRowsNow();
    const current = targetSubscription()?.id && globalNames.key === globalNamesInput(rows).key ? globalNames : { state: "", rows: [] };
    const blocked = current.rows.filter(isBlockedName);
    const unknown = current.rows.some(r => r.state === "unknown");
    // A name that is used again or shared is not an error, but the operator must know it.
    const listed = blocked.length ? blocked : current.rows.filter(r => r.state === "reused" || r.state === "shared");
    box.hidden = current.state === "";
    box.dataset.state = blocked.length ? "blocked" : current.state === "done" && !unknown ? "ok" : "";
    setText("global-names-text", blocked.length ? text("globalNamesBlocked")
      : current.state === "checking" ? text("globalNamesChecking")
      : current.state === "failed" || unknown ? text("globalNamesUnknown")
      : text("globalNamesFree")(current.rows.length));
    const list = $("global-names-list");
    list.hidden = listed.length === 0;
    list.replaceChildren(...listed.map(r => {
      const item = document.createElement("li");
      const name = document.createElement("span");
      name.className = "mono-id";
      name.textContent = r.name;
      item.append(name, ` — ${(locale === "ko" && r.detail_ko) || r.detail || ""}`);
      return item;
    }));
    $("global-names-edit").hidden = blocked.length === 0;
    for (const input of qsa("#naming-preview-body input[data-resource-key]")) {
      const tag = input.closest("tr")?.querySelector(".naming-global-tag");
      if (!tag) continue;
      const row = current.rows.find(r => r.key === input.dataset.resourceKey && r.name === input.value.trim());
      const state = isBlockedName(row) ? "blocked" : row && row.state !== "unknown" ? "ok" : "";
      tag.dataset.state = state;
      tag.textContent = text(state === "blocked" ? "globalTagBlocked" : state === "ok" ? "globalTagOk" : "globalTag");
      tag.title = row ? ((locale === "ko" && row.detail_ko) || row.detail || "") : "";
      // The name follows the rules, but Azure cannot create it.
      const check = input.closest("tr").querySelector(".naming-status-ok, .naming-status-err");
      if (!check) continue;
      const shownInUse = check.textContent === text("globalNameInUse");
      if ((state === "blocked") === shownInUse) continue;
      check.className = shownInUse ? "naming-status-ok" : "naming-status-err";
      check.textContent = shownInUse ? "✓ OK" : text("globalNameInUse");
    }
  }
  function focusBlockedName(row) {
    if ($("naming-disclosure")) $("naming-disclosure").open = true;
    const input = qs(`#naming-preview-body input[data-resource-key="${escapeAttrValue(row.key)}"]`);
    input?.scrollIntoView({ block: "center" });
    input?.focus();
  }
  function scheduleServerNamingPreview(runtimeVal, dbPlacement, regionVal) {
    if (!connected || destroyed) return;
    const cfg = readNamingConfigFromUi();
    const srvCustomRg = serverCustomResourceGroup();
    const explicitRg = rgManuallyEdited ? ($("resource-group")?.value || "").trim() : srvCustomRg;
    const explicitVnet = submittedVnetName();
    const explicitCidr = ($("vnet-cidr")?.value || "").trim();
    const body = {
      install_target: getSelectedInstallTarget(),
      runtime_platform: runtimeVal,
      database_placement: dbPlacement,
      region: regionVal,
      resource_group: explicitRg || null,
      vnet_name: explicitVnet || null,
      vnet_cidr: explicitCidr || null,
      network_access_mode: getSelectedNetworkMode(),
      private_dns_mode: $("private-dns-mode")?.value || "auto",
      private_dns_resource_group: ($("private-dns-rg")?.value || "").trim() || null,
      console_allowed_cidrs: acceptsAllowedCidrs() ? (($("console-allowed-cidrs")?.value || "").trim() || null) : null,
      ...(egressInputError(getSelectedNetworkMode(), getEgressInputs()) ? {} : getEgressInputs()),
      ...(observeInputError(getObserveInputs()) ? {} : getObserveInputs()),
      ai_model: getAiModelInput(),
      edition: $("edition-select")?.value || "lite-observe-alert",
      hub_app_name: ($("hub-app-name")?.value || "").trim() || null,
      naming: getSelectedInstallTarget() === "lifecycle-hub" ? null : cfg,
    };
    const key = JSON.stringify([targetSubscription()?.id || "", body]);
    if (key === lastServerPreviewKey) return;
    lastServerPreviewKey = key;
    clearTimeout(serverPreviewTimer);
    const seq = ++serverPreviewSeq;
    serverPreviewTimer = setTimeout(async () => {
      try {
        const res = await request("naming/preview", body);
        if (destroyed || seq !== serverPreviewSeq) return;
        if (Array.isArray(res?.planned_resources) && res.planned_resources.length > 0) {
          lastServerPreview = {
            key,
            rows: res.planned_resources,
            fixed: Array.isArray(res.fixed_resources) ? res.fixed_resources : [],
            whitelist: res.network_whitelist || null,
          };
          renderNamingTableRows(res.planned_resources, res.fixed_resources || [], runtimeVal, dbPlacement, regionVal, true, res.network_whitelist || null);
          syncGlobalNamesUi();
          renderNetworkWhitelistCard("step2-whitelist-card", res.network_whitelist || status?.guided_profile?.network_whitelist || null, "step2-wl-summary-pills");
        }
      } catch {
        // Keep client preview silently if server preview rejects partial in-progress input
      }
    }, 180);
  }
  const whitelistFilterState = Object.create(null);
  function buildWhitelistHandoffText(wl, isKo) {
    const isFinal = wl.stage === "post-deploy";
    const stageTag = isFinal
      ? (isKo ? "[최종 확정본 · 실제 Azure 배포 결과]" : "[FINAL CONFIRMED · Live Azure Deployment]")
      : (isKo ? "[사전 협의용 · 배포 전 계획]" : "[PRE-DEPLOY PLAN · For Firewall Review]");
    const sp = wl.subnet_plan || {};
    const pes = Array.isArray(wl.private_endpoints) ? wl.private_endpoints : [];
    const notes = Array.isArray(wl.dns_notes) ? wl.dns_notes : [];
    const lines = [
      `${stageTag} FDAI Azure ${isKo ? "네트워크 · Private Endpoint · 방화벽 화이트리스트" : "Network, Private Endpoint & Firewall Whitelist"}`,
      "=".repeat(72),
      `${isKo ? "배포 대상" : "Target"}: ${wl.install_target === "lifecycle-hub" ? "Always-on Lifecycle Hub (ACA)" : `FDAI Console (${wl.runtime_platform} / ${wl.database_placement})`}`,
      `${isKo ? "리전 / 리소스 그룹" : "Region / RG"}: ${wl.region || "-"} / ${wl.resource_group || "-"}`,
      ...(wl.read_access?.observe_scope ? [`${isKo ? "에디션 / 읽기 권한 범위" : "Edition / Read access"}: ${formatEditionShort(wl.edition)} / ${formatObserveScope(wl.read_access)}`] : []),
      `${isKo ? "네트워크 모드" : "Network Mode"}: ${wl.network_access_mode || "public"}${wl.console_allowed_cidrs ? ` (Console CIDRs: ${wl.console_allowed_cidrs})` : ""}`,
    ];
    if (sp.vnet_enabled) {
      lines.push(`VNet: ${sp.vnet_name || "auto"} (${sp.vnet_cidr || "auto /24"})`);
      for (const sn of (Array.isArray(sp.subnets) ? sp.subnets : [])) {
        lines.push(`  - Subnet ${sn.name}: ${sn.cidr} (${isKo ? (sn.purpose_ko || sn.purpose) : sn.purpose})`);
      }
      if (sp.aks_overlay) {
        lines.push(`  - AKS Overlay: Service ${sp.aks_overlay.service_cidr} (DNS ${sp.aks_overlay.dns_service_ip}) · Pod ${sp.aks_overlay.pod_cidr}`);
      }
    }
    if (pes.length > 0) {
      lines.push("", isKo ? "## 1. Private Endpoint & Private DNS 연결 목록" : "## 1. Private Endpoints & Private DNS");
      for (const pe of pes) {
        const ips = Array.isArray(pe.assigned_ips) && pe.assigned_ips.length > 0
          ? pe.assigned_ips.join(", ")
          : `${pe.subnet_cidr} (${pe.ip_count || 1} IP${(pe.ip_count || 1) > 1 ? "s" : ""})`;
        const fqdns = Array.isArray(pe.fqdns) ? pe.fqdns.join(", ") : "";
        lines.push(`- ${pe.pe_name} -> ${pe.target_resource} [${pe.ports}]`);
        lines.push(`    DNS Zone: ${pe.dns_zone} (RG: ${pe.dns_rg}, Link: ${pe.dns_link_name}) | FQDN: ${fqdns}`);
        lines.push(`    Subnet/IP: ${pe.subnet_name} / ${ips} | Public Access: ${pe.public_access_disabled ? "Disabled" : "Enabled"}`);
      }
    }
    const { headers, rows } = whitelistExportSheets(wl, isKo)[0];
    lines.push("", isKo ? "## 2. 방화벽 화이트리스트 규칙 (Inbound / PE·내부 / Outbound)" : "## 2. Firewall Whitelist Rules");
    lines.push(`| ${headers.slice(0, 9).join(" | ")} |`);
    lines.push(`| ${headers.slice(0, 9).map(() => "---").join(" | ")} |`);
    for (const row of rows) {
      lines.push(`| ${row.slice(0, 9).map(v => String(v).replace(/\|/g, "/")).join(" | ")} |`);
    }
    if (notes.length > 0) {
      lines.push("", isKo ? "## 3. DNS · 네트워크 참고사항" : "## 3. DNS & Network Notes");
      for (const n of notes) lines.push(`- ${isKo ? (n.ko || n.en) : (n.en || n.ko)}`);
    }
    return lines.join("\n");
  }
  function flashButtonLabel(btn, copiedText, originalText) {
    btn.textContent = copiedText;
    setTimeout(() => { btn.textContent = originalText; }, 1800);
  }
  function copyTextToClipboard(str, btn, copiedText, originalText) {
    if (navigator.clipboard && navigator.clipboard.writeText) {
      navigator.clipboard.writeText(str).then(() => flashButtonLabel(btn, copiedText, originalText)).catch(() => {});
    } else {
      const ta = document.createElement("textarea");
      ta.value = str;
      ta.style.position = "fixed";
      ta.style.opacity = "0";
      document.body.appendChild(ta);
      ta.select();
      try { document.execCommand("copy"); flashButtonLabel(btn, copiedText, originalText); } catch { /* ignore */ }
      ta.remove();
    }
  }
  function downloadFile(name, content, type) {
    const url = URL.createObjectURL(new Blob([content], { type }));
    const a = document.createElement("a");
    a.href = url;
    a.download = name;
    document.body.appendChild(a);
    a.click();
    a.remove();
    URL.revokeObjectURL(url);
  }
  function networkDiagram(wl, isKo) {
    const egress = wl.egress || {};
    const hub = hubSearch.vnets.find(v => sameText(v.id, egress.hub_vnet_id));
    const hop = hub?.next_hops.find(h => h.ip === egress.next_hop_ip) || null;
    return globalThis.__fdaiNetworkDiagram?.networkDiagramSvg(wl, { isKo, plain: value => wlPlain(value, isKo), nextHop: hop }) || "";
  }
  // The firewall change can take days, so the choice stays in this browser until the person comes back.
  const FEATURES_KEY = "fdai_setup_firewall_features";
  let chosenFeatures = null;
  try { chosenFeatures = JSON.parse(localStorage.getItem(FEATURES_KEY) || "null"); } catch { /* the defaults apply */ }
  const installDocument = () => globalThis.__fdaiInstallDocument;
  const featuresOf = wl => Array.isArray(chosenFeatures) ? chosenFeatures : installDocument()?.defaultFeatures(wl) || [];
  const withChosenFeatures = wl => installDocument()?.selectFeatures(wl, featuresOf(wl)) || wl;
  const documentOptions = () => {
    const isKo = locale === "ko";
    return { isKo, features: featuresOf(launchPlan), plain: wlPlain, destinations: wlDestinations, ports: wlPorts };
  };
  const firewallRequest = () => launchPlan && installDocument() ? installDocument().requestText(launchPlan, documentOptions()) : "";
  function downloadInstallDocument() {
    if (!launchPlan) return;
    const options = documentOptions(), planned = status.review?.planned_resources || status.guided_profile?.planned_resources || [];
    const html = installDocument().documentHtml(launchPlan, {
      ...options, diagram: networkDiagram(withChosenFeatures(launchPlan), options.isKo), date: new Date().toLocaleDateString(options.isKo ? "ko-KR" : "en-GB"),
      version: $("launch-version").textContent, subscription: $("launch-subscription").textContent, resources: planned,
    });
    downloadFile(`fdai-network-document-${String(launchPlan.resource_group || "fdai").replace(/[^a-zA-Z0-9_-]/g, "-")}.html`, html, "text/html;charset=utf-8");
  }
  function renderInstallDocument() {
    const wl = launchPlan, isKo = locale === "ko", features = Array.isArray(wl?.features) ? wl.features : [], chosen = featuresOf(wl);
    $("document-card").hidden = !wl || !installDocument();
    if (!wl) return;
    const plan = wl.subnet_plan || {};
    $("document-range").hidden = !plan.vnet_enabled || !/auto/.test(plan.vnet_cidr || "auto");
    $("document-features").hidden = features.length === 0;
    setText("document-features-count", text("documentFeaturesCount")(features.filter(f => chosen.includes(f.id)).length));
    const host = $("document-feature-list"), key = JSON.stringify([locale, features, chosen]);
    if (host.dataset.key === key) return;
    host.dataset.key = key;
    const pick = (row, name) => (isKo ? row[`${name}_ko`] : "") || row[name] || "";
    const span = (className, value) => { const el = document.createElement("span"); el.className = className; el.textContent = value; return el; };
    const focused = document.activeElement?.dataset?.feature;
    host.replaceChildren(...(wl.feature_groups || []).map(group => {
      const box = document.createElement("fieldset"), legend = document.createElement("legend");
      legend.textContent = pick(group, "name");
      box.append(legend, ...features.filter(f => f.group === group.id).map(f => {
        const row = document.createElement("label"), input = document.createElement("input"), body = document.createElement("span");
        row.className = "feature-option";
        input.type = "checkbox";
        input.dataset.feature = f.id;
        input.checked = chosen.includes(f.id);
        input.addEventListener("change", () => {
          const now = featuresOf(launchPlan);
          chosenFeatures = input.checked ? [...now, f.id] : now.filter(id => id !== f.id);
          try { localStorage.setItem(FEATURES_KEY, JSON.stringify(chosenFeatures)); } catch { /* kept for this page */ }
          launchWhitelist = withChosenFeatures(launchPlan);
          renderNetworkWhitelistCard("review-whitelist-card", launchPlan);
          renderLaunch();
        });
        const hosts = wl.rules.find(rule => rule.feature === f.id)?.fqdns || [];
        body.append(span("feature-name", pick(f, "name")), span("feature-hosts", hosts.join(", ") || pick(f, "own_address")));
        if (input.checked) for (const note of [hosts.length && pick(f, "own_address"), pick(f, "inbound"), pick(f, "alternative")]) if (note) body.append(span("feature-note", note));
        row.append(input, body);
        return row;
      }));
      return box;
    }));
    if (focused) host.querySelector(`[data-feature="${focused}"]`)?.focus();
  }
  function appendNetworkDiagram(panel, wl, isKo) {
    const svg = networkDiagram(wl, isKo);
    if (!svg) return;
    const parse = () => document.importNode(new DOMParser().parseFromString(svg, "image/svg+xml").documentElement, true);
    const section = document.createElement("section");
    const head = document.createElement("div");
    head.className = "wl-subhead";
    const title = document.createElement("span");
    title.className = "wl-subhead-title";
    title.textContent = isKo ? "아키텍처 다이어그램" : "Architecture diagram";
    const actions = document.createElement("div");
    actions.className = "wl-actions";
    const button = (action, label, onClick) => {
      const el = document.createElement("button");
      el.type = "button";
      el.className = "quiet";
      el.dataset.wlAction = action;
      el.textContent = label;
      el.addEventListener("click", onClick);
      actions.appendChild(el);
    };
    const closeLabel = isKo ? "닫기" : "Close";
    button("enlarge-diagram", isKo ? "크게 보기" : "Enlarge", () => {
      const dialog = document.createElement("dialog");
      dialog.className = "wl-diagram-dialog";
      dialog.setAttribute("aria-label", title.textContent);
      const close = document.createElement("button");
      close.type = "button";
      close.className = "quiet";
      close.textContent = closeLabel;
      close.addEventListener("click", () => dialog.close());
      const scroll = document.createElement("div");
      scroll.className = "wl-diagram-scroll";
      scroll.tabIndex = 0;
      scroll.appendChild(parse());
      dialog.append(close, scroll);
      // Escape closes this picture only, not the wizard window behind it.
      dialog.addEventListener("keydown", event => {
        if (event.key !== "Escape") return;
        event.preventDefault();
        event.stopPropagation();
        dialog.close();
      });
      for (const name of ["cancel", "close"]) dialog.addEventListener(name, event => event.stopPropagation());
      dialog.addEventListener("close", () => dialog.remove());
      (panel.closest(".setup-wizard-root") || document.body).appendChild(dialog);
      dialog.showModal();
    });
    button("save-diagram", isKo ? "이미지 저장 (PNG)" : "Save image (PNG)", () => {
      const image = new Image();
      image.onload = () => {
        const canvas = document.createElement("canvas");
        canvas.width = image.width * 2;
        canvas.height = image.height * 2;
        canvas.getContext("2d").drawImage(image, 0, 0, canvas.width, canvas.height);
        const rg = String(wl.resource_group || "fdai").replace(/[^a-zA-Z0-9_-]/g, "-");
        canvas.toBlob(blob => { if (blob) downloadFile(`fdai-architecture-${rg}.png`, blob, "image/png"); });
      };
      image.src = `data:image/svg+xml,${encodeURIComponent(svg)}`;
    });
    head.append(title, actions);
    const scroll = document.createElement("div");
    scroll.className = "wl-diagram-scroll wl-diagram";
    scroll.tabIndex = 0;
    scroll.appendChild(parse());
    section.append(head, scroll);
    panel.appendChild(section);
  }
  function renderNetworkWhitelistCard(hostId, plan, summaryPillsId) {
    const host = $(hostId), wl = withChosenFeatures(plan);
    const isKo = locale === "ko";
    if (summaryPillsId && $(summaryPillsId)) {
      const pillWrap = $(summaryPillsId);
      if (!wl) {
        pillWrap.replaceChildren();
      } else {
        const peCount = Array.isArray(wl.private_endpoints) ? wl.private_endpoints.length : 0;
        const ruleCount = Array.isArray(wl.rules) ? wl.rules.length : 0;
        const p1 = document.createElement("span");
        p1.className = "wl-count-chip";
        p1.textContent = isKo ? `PE ${peCount}건` : `${peCount} PEs`;
        const p2 = document.createElement("span");
        p2.className = "wl-count-chip";
        p2.textContent = isKo ? `규칙 ${ruleCount}건` : `${ruleCount} rules`;
        const p3 = document.createElement("span");
        p3.className = "wl-stage-pill";
        p3.dataset.stage = wl.stage === "post-deploy" ? "post-deploy" : "pre-deploy";
        p3.textContent = wl.stage === "post-deploy"
          ? (isKo ? "최종 확정본" : "Confirmed")
          : (isKo ? "사전 협의용" : "Pre-deploy");
        pillWrap.replaceChildren(p1, p2, p3);
      }
    }
    if (!host) return;
    if (!wl || !Array.isArray(wl.rules)) {
      host.hidden = true;
      host.replaceChildren();
      return;
    }
    host.hidden = false;
    const isFinal = wl.stage === "post-deploy";
    const pes = Array.isArray(wl.private_endpoints) ? wl.private_endpoints : [];
    const allRules = wl.rules;
    const sp = wl.subnet_plan || {};
    const activeFilter = whitelistFilterState[hostId] || "all";

    const panel = document.createElement("div");
    panel.className = "wl-panel";

    // 1. Header and export buttons
    const header = document.createElement("div");
    header.className = "wl-header";
    const hMain = document.createElement("div");
    hMain.className = "wl-header-main";
    const titleRow = document.createElement("div");
    titleRow.className = "wl-title-row";
    const titleEl = document.createElement("strong");
    titleEl.textContent = isKo
      ? "네트워크 · Private Endpoint · 방화벽 화이트리스트"
      : "Network, Private Endpoint & Firewall Whitelist";
    const stagePill = document.createElement("span");
    stagePill.className = "wl-stage-pill";
    stagePill.dataset.stage = isFinal ? "post-deploy" : "pre-deploy";
    stagePill.textContent = isFinal
      ? (isKo ? "최종 확정본 · 실측 IP/FQDN" : "Final · Observed IPs/FQDNs")
      : runKind() ? text("wlUsed") : (isKo ? "사전 협의용 · 배포 전 계획" : "Pre-deploy · Review Plan");
    titleRow.append(titleEl, stagePill);
    const subEl = document.createElement("p");
    subEl.className = "wl-subtitle";
    const rtTxt = wl.install_target === "lifecycle-hub" ? "Lifecycle Hub (ACA)" : (wl.runtime_platform === "aks" ? "AKS" : "ACA");
    subEl.textContent = `${rtTxt} · ${wl.database_placement || ""} · ${wl.network_access_mode || "public"} · ${wl.region || ""}`;
    hMain.append(titleRow, subEl);

    const actions = document.createElement("div");
    actions.className = "wl-actions";
    const copyNetLabel = isKo ? "네트워크 담당자용 복사" : "Copy for Network Team";
    const copyTsvLabel = isKo ? "엑셀 붙여넣기 복사" : "Copy for Excel (TSV)";
    const dlCsvLabel = isKo ? "CSV 다운로드" : "Download CSV";
    const copiedTxt = isKo ? "복사됨 ✓" : "Copied ✓";

    const btnCopyNet = document.createElement("button");
    btnCopyNet.type = "button";
    btnCopyNet.className = "quiet wl-btn-primary";
    btnCopyNet.dataset.wlAction = "copy-handoff";
    btnCopyNet.textContent = copyNetLabel;
    btnCopyNet.addEventListener("click", () => {
      copyTextToClipboard(buildWhitelistHandoffText(wl, isKo), btnCopyNet, copiedTxt, copyNetLabel);
    });

    const btnCopyTsv = document.createElement("button");
    btnCopyTsv.type = "button";
    btnCopyTsv.className = "quiet";
    btnCopyTsv.dataset.wlAction = "copy-tsv";
    btnCopyTsv.textContent = copyTsvLabel;
    btnCopyTsv.addEventListener("click", () => {
      const sheet = whitelistExportSheets(wl, isKo)[0];
      const tsv = [sheet.headers, ...sheet.rows].map(r => r.map(wlTsvEscape).join("\t")).join("\n");
      const plain = () => copyTextToClipboard(tsv, btnCopyTsv, copiedTxt, copyTsvLabel);
      // Excel keeps the column widths and header style of an HTML table. Plain text is the fallback.
      if (typeof ClipboardItem !== "function" || !navigator.clipboard?.write) return plain();
      navigator.clipboard.write([new ClipboardItem({
        "text/html": new Blob([sheetHtml(sheet)], { type: "text/html" }),
        "text/plain": new Blob([tsv], { type: "text/plain" }),
      })]).then(() => flashButtonLabel(btnCopyTsv, copiedTxt, copyTsvLabel), plain);
    });

    const btnCsv = document.createElement("button");
    btnCsv.type = "button";
    btnCsv.className = "quiet";
    btnCsv.dataset.wlAction = "download-csv";
    btnCsv.textContent = dlCsvLabel;
    const rgSlug = String(wl.resource_group || "fdai").replace(/[^a-zA-Z0-9_-]/g, "-");
    const fileName = `fdai-network-whitelist-${rgSlug}-${isFinal ? "final" : "pre"}`;
    btnCsv.addEventListener("click", () => {
      const sheet = whitelistExportSheets(wl, isKo)[0];
      const csv = "\uFEFF" + [sheet.headers, ...sheet.rows].map(r => r.map(wlCsvEscape).join(",")).join("\r\n");
      downloadFile(`${fileName}.csv`, csv, "text/csv;charset=utf-8");
    });
    const btnXlsx = document.createElement("button");
    btnXlsx.type = "button";
    btnXlsx.className = "quiet";
    btnXlsx.dataset.wlAction = "download-xlsx";
    btnXlsx.textContent = isKo ? "엑셀 다운로드" : "Download Excel";
    btnXlsx.addEventListener("click", () => {
      downloadFile(`${fileName}.xlsx`, buildXlsx(whitelistExportSheets(wl, isKo)),
        "application/vnd.openxmlformats-officedocument.spreadsheetml.sheet");
    });
    actions.append(btnCopyNet, btnXlsx, btnCopyTsv, btnCsv);
    header.append(hMain, actions);
    panel.appendChild(header);

    // 2. VNet / Subnet / AKS Overlay KPI strip
    if (sp.vnet_enabled) {
      const sGrid = document.createElement("div");
      sGrid.className = "wl-subnet-grid";
      const addTile = (lbl, cidr, desc, isOverlay) => {
        const tile = document.createElement("div");
        tile.className = isOverlay ? "wl-subnet-tile wl-subnet-tile--overlay" : "wl-subnet-tile";
        const lEl = document.createElement("div");
        lEl.className = "wl-subnet-label";
        lEl.textContent = lbl;
        const cEl = document.createElement("div");
        cEl.className = "wl-subnet-cidr";
        cEl.textContent = cidr;
        const dEl = document.createElement("div");
        dEl.className = "wl-subnet-desc";
        dEl.textContent = desc;
        tile.append(lEl, cEl, dEl);
        sGrid.appendChild(tile);
      };
      addTile("VNet", sp.vnet_cidr || "auto /24", sp.vnet_name || "auto", false);
      for (const sn of (Array.isArray(sp.subnets) ? sp.subnets : [])) {
        addTile(sn.name || sn.key, sn.cidr || "-", isKo ? (sn.purpose_ko || sn.purpose || "") : (sn.purpose || ""), false);
      }
      if (sp.aks_overlay) {
        addTile(
          isKo ? "AKS Overlay 대역 (충돌 점검)" : "AKS Overlay CIDRs (check overlap)",
          `Svc ${sp.aks_overlay.service_cidr} · Pod ${sp.aks_overlay.pod_cidr}`,
          `CoreDNS ${sp.aks_overlay.dns_service_ip}:53 · ${sp.aks_overlay.network_dataplane || "cilium"}`,
          true,
        );
      }
      panel.appendChild(sGrid);
    }

    appendNetworkDiagram(panel, wl, isKo);

    // 3. Private Endpoints & Private DNS Table
    if (pes.length > 0) {
      const peWrap = document.createElement("div");
      const peHead = document.createElement("div");
      peHead.className = "wl-subhead";
      const peTitle = document.createElement("span");
      peTitle.className = "wl-subhead-title";
      peTitle.textContent = isKo ? "Private Endpoint & Private DNS 연결" : "Private Endpoints & Private DNS";
      const peChip = document.createElement("span");
      peChip.className = "wl-count-chip";
      peChip.textContent = isKo ? `${pes.length}개 연결` : `${pes.length} links`;
      peTitle.appendChild(peChip);
      peHead.appendChild(peTitle);
      peWrap.appendChild(peHead);

      const tWrap = document.createElement("div");
      tWrap.className = "wl-table-wrap";
      const tbl = document.createElement("table");
      tbl.className = "wl-table";
      const thead = document.createElement("thead");
      const hr = document.createElement("tr");
      for (const col of (isKo
        ? ["Private Endpoint · 대상", "서브넷 · 할당 IP", "Private DNS Zone · 해석 도메인", "포트 · 접근 정책"]
        : ["Private Endpoint · Target", "Subnet · Assigned IP", "Private DNS Zone · FQDNs", "Ports · Public Access"])) {
        const th = document.createElement("th");
        th.textContent = col;
        hr.appendChild(th);
      }
      thead.appendChild(hr);
      const tbody = document.createElement("tbody");
      for (const pe of pes) {
        const tr = document.createElement("tr");
        // Col 1: PE & Target
        const td1 = document.createElement("td");
        const s1 = document.createElement("div");
        s1.className = "wl-cell-stack";
        const t1 = document.createElement("span");
        t1.className = "wl-cell-title";
        t1.textContent = isKo ? (pe.target_type_ko || pe.target_type || pe.target_resource) : (pe.target_type || pe.target_resource);
        const m1 = document.createElement("span");
        m1.className = "wl-mono-list";
        m1.textContent = `${pe.pe_name} → ${pe.target_resource}`;
        s1.append(t1, m1);
        td1.appendChild(s1);
        // Col 2: Subnet & IP
        const td2 = document.createElement("td");
        const s2 = document.createElement("div");
        s2.className = "wl-cell-stack";
        const snEl = document.createElement("span");
        snEl.className = "wl-cell-sub";
        snEl.textContent = `${pe.subnet_name} (${pe.subnet_cidr})`;
        s2.appendChild(snEl);
        if (Array.isArray(pe.assigned_ips) && pe.assigned_ips.length > 0) {
          for (const ip of pe.assigned_ips) {
            const c = document.createElement("span");
            c.className = "wl-mono-chip wl-mono-chip--observed";
            c.textContent = ip;
            s2.appendChild(c);
          }
        } else {
          const c = document.createElement("span");
          c.className = "wl-mono-chip";
          const cnt = pe.ip_count || 1;
          c.textContent = isKo ? `배포 시 사설 IP ${cnt}개 할당` : `${cnt} private IP${cnt > 1 ? "s" : ""} at deploy`;
          s2.appendChild(c);
        }
        td2.appendChild(s2);
        // Col 3: DNS Zone & FQDNs
        const td3 = document.createElement("td");
        const s3 = document.createElement("div");
        s3.className = "wl-cell-stack";
        const zEl = document.createElement("span");
        zEl.className = "wl-mono-chip";
        zEl.textContent = pe.dns_zone || "-";
        s3.appendChild(zEl);
        const fList = document.createElement("div");
        fList.className = "wl-mono-list";
        for (const fq of (Array.isArray(pe.fqdns) ? pe.fqdns : [])) {
          const fl = document.createElement("span");
          fl.textContent = fq;
          fList.appendChild(fl);
        }
        const metaDns = document.createElement("span");
        metaDns.className = "wl-cell-sub";
        metaDns.textContent = `RG: ${pe.dns_rg || "-"} · Link: ${pe.dns_link_name || "-"}`;
        s3.append(fList, metaDns);
        td3.appendChild(s3);
        // Col 4: Ports & Public policy
        const td4 = document.createElement("td");
        const s4 = document.createElement("div");
        s4.className = "wl-cell-stack";
        const pChip = document.createElement("span");
        pChip.className = "wl-mono-chip";
        pChip.textContent = pe.ports || "-";
        const pubTag = document.createElement("span");
        pubTag.className = "wl-life-badge";
        pubTag.dataset.life = pe.public_access_disabled ? "always-on" : "deploy-only";
        pubTag.textContent = pe.public_access_disabled
          ? (isKo ? "Public 차단" : "Public Disabled")
          : (isKo ? "Public 허용" : "Public Enabled");
        s4.append(pChip, pubTag);
        td4.appendChild(s4);
        tr.append(td1, td2, td3, td4);
        tbody.appendChild(tr);
      }
      tbl.append(thead, tbody);
      tWrap.appendChild(tbl);
      peWrap.appendChild(tWrap);
      panel.appendChild(peWrap);
    }

    // 4. Firewall Whitelist Rules + Filter pills
    const rulesWrap = document.createElement("div");
    const rHead = document.createElement("div");
    rHead.className = "wl-subhead";
    const rTitle = document.createElement("span");
    rTitle.className = "wl-subhead-title";
    rTitle.textContent = isKo ? "방화벽 화이트리스트 전체 목록" : "Firewall Whitelist Rules";
    const filterBar = document.createElement("div");
    filterBar.className = "wl-filter-bar";
    filterBar.setAttribute("role", "group");
    filterBar.setAttribute("aria-label", isKo ? "화이트리스트 필터" : "Whitelist filter");

    const filterDefs = [
      { id: "all", label: isKo ? "전체" : "All", pred: () => true },
      { id: "inbound", label: isKo ? "운영자 Inbound" : "Inbound", pred: r => r.direction === "inbound" },
      { id: "internal", label: isKo ? "PE · 내부" : "PE / Internal", pred: r => r.direction === "internal" },
      { id: "deploy-only", label: isKo ? "배포 시점만" : "Deploy-only", pred: r => r.lifecycle === "deploy-only" },
      { id: "always-on", label: isKo ? "상시 필수" : "Always-on", pred: r => r.lifecycle === "always-on" },
      { id: "optional", label: isKo ? "선택" : "Optional", pred: r => r.lifecycle === "optional" },
    ];
    for (const fd of filterDefs) {
      const cnt = allRules.filter(fd.pred).length;
      if (fd.id !== "all" && cnt === 0) continue;
      const pill = document.createElement("button");
      pill.type = "button";
      pill.className = `wl-filter-pill${activeFilter === fd.id ? " is-active" : ""}`;
      pill.textContent = `${fd.label} (${cnt})`;
      pill.addEventListener("click", () => {
        whitelistFilterState[hostId] = fd.id;
        renderNetworkWhitelistCard(hostId, wl, summaryPillsId);
      });
      filterBar.appendChild(pill);
    }
    rHead.append(rTitle, filterBar);
    rulesWrap.appendChild(rHead);

    const activePred = (filterDefs.find(f => f.id === activeFilter) || filterDefs[0]).pred;
    const filteredRules = allRules.filter(activePred);

    const rtWrap = document.createElement("div");
    rtWrap.className = "wl-table-wrap";
    const rTbl = document.createElement("table");
    rTbl.className = "wl-table";
    const rThead = document.createElement("thead");
    const rHr = document.createElement("tr");
    for (const col of (isKo
      ? ["방향 · 시점", "출발지 → 목적지 · 용도", "도메인 (FQDN)", "IP / CIDR · Service Tag", "포트 · 상태"]
      : ["Direction · Scope", "Source → Target · Purpose", "Domains (FQDN)", "IP / CIDR · Service Tag", "Ports · Status"])) {
      const th = document.createElement("th");
      th.textContent = col;
      rHr.appendChild(th);
    }
    rThead.appendChild(rHr);
    const rTbody = document.createElement("tbody");
    for (const r of filteredRules) {
      const tr = document.createElement("tr");
      // Col 1: direction + lifecycle
      const td1 = document.createElement("td");
      const bRow = document.createElement("div");
      bRow.className = "wl-cell-stack";
      const dB = document.createElement("span");
      dB.className = "wl-dir-badge";
      dB.dataset.dir = r.direction || "outbound";
      dB.textContent = wlFormatDirection(r.direction, isKo);
      const lB = document.createElement("span");
      lB.className = "wl-life-badge";
      lB.dataset.life = r.lifecycle || "always-on";
      lB.textContent = wlFormatLifecycle(r.lifecycle, isKo);
      bRow.append(dB, lB);
      td1.appendChild(bRow);

      // Col 2: source -> target + purpose + note
      const td2 = document.createElement("td");
      const s2 = document.createElement("div");
      s2.className = "wl-cell-stack";
      const tgt = document.createElement("span");
      tgt.className = "wl-cell-title";
      tgt.textContent = wlPlain(r.target_resource, isKo) || "-";
      const src = document.createElement("span");
      src.className = "wl-cell-sub";
      src.textContent = `${isKo ? "출발" : "From"}: ${isKo ? (r.source_ko || r.source) : r.source}`;
      const purp = document.createElement("span");
      purp.className = "wl-cell-sub";
      purp.textContent = isKo ? (r.purpose_ko || r.purpose) : r.purpose;
      s2.append(tgt, src, purp);
      const noteTxt = isKo ? (r.notes_ko || r.notes) : r.notes;
      if (noteTxt) {
        const nt = document.createElement("span");
        nt.className = "wl-cell-sub";
        nt.textContent = noteTxt;
        s2.appendChild(nt);
      }
      td2.appendChild(s2);

      // Col 3: FQDNs
      const td3 = document.createElement("td");
      const fBox = document.createElement("div");
      fBox.className = "wl-mono-list";
      for (const fq of (Array.isArray(r.fqdns) ? r.fqdns : [])) {
        const spn = document.createElement("span");
        spn.textContent = fq;
        fBox.appendChild(spn);
      }
      td3.appendChild(fBox);

      // Col 4: IP/CIDR + Service Tag
      const td4 = document.createElement("td");
      const s4 = document.createElement("div");
      s4.className = "wl-cell-stack";
      if (r.ip_or_cidr) {
        const ipChip = document.createElement("span");
        ipChip.className = r.resolution === "observed" ? "wl-mono-chip wl-mono-chip--observed" : "wl-mono-chip";
        ipChip.textContent = r.ip_or_cidr;
        s4.appendChild(ipChip);
      }
      if (r.service_tag) {
        const stEl = document.createElement("span");
        stEl.className = "wl-svc-tag";
        stEl.textContent = `Tag: ${r.service_tag}`;
        s4.appendChild(stEl);
      }
      td4.appendChild(s4);

      // Col 5: Ports + Resolution
      const td5 = document.createElement("td");
      const s5 = document.createElement("div");
      s5.className = "wl-cell-stack";
      const pChip = document.createElement("span");
      pChip.className = "wl-mono-chip";
      pChip.textContent = r.protocol_ports || "-";
      const rTag = document.createElement("span");
      rTag.className = "wl-status-tag";
      rTag.dataset.res = r.resolution || "deterministic";
      rTag.textContent = wlFormatResolution(r.resolution, isKo);
      s5.append(pChip, rTag);
      td5.appendChild(s5);

      tr.append(td1, td2, td3, td4, td5);
      rTbody.appendChild(tr);
    }
    rTbl.append(rThead, rTbody);
    rtWrap.appendChild(rTbl);
    rulesWrap.appendChild(rtWrap);
    panel.appendChild(rulesWrap);

    // 5. DNS / Operational Notes
    const notes = Array.isArray(wl.dns_notes) ? wl.dns_notes : [];
    if (notes.length > 0) {
      const ul = document.createElement("ul");
      ul.className = "wl-notes-box";
      for (const n of notes) {
        const li = document.createElement("li");
        li.textContent = isKo ? (n.ko || n.en || "") : (n.en || n.ko || "");
        ul.appendChild(li);
      }
      panel.appendChild(ul);
    }

    host.replaceChildren(panel);
  }
  // The new abbreviation when a manual edit changed only the abbreviation of the rule's name, else "".
  function editedAbbreviation(ruleName, edited, code, hyphenated) {
    if (!code) return "";
    for (let at = ruleName.indexOf(code); at >= 0; at = ruleName.indexOf(code, at + 1)) {
      const before = ruleName.slice(0, at);
      const after = ruleName.slice(at + code.length);
      if (hyphenated && (/[^-_]$/.test(before) || /^[^-_]/.test(after))) continue;
      if (edited.length <= before.length + after.length || !edited.startsWith(before) || !edited.endsWith(after)) continue;
      const next = edited.slice(before.length, edited.length - after.length);
      if (next !== code && /^[a-z0-9]{1,10}$/.test(next)) return next;
    }
    return "";
  }
  function findAbbreviationOffer(key, runtimeVal, dbPlacement, regionVal) {
    const cfg = readNamingConfigFromUi();
    const edited = String(namingOverrides[key] || "").toLowerCase();
    const kind = Object.keys(TYPE_CODE_KEYS).find(k => TYPE_CODE_KEYS[k].includes(key));
    if (!kind || !edited || !hasCustomPatternInputs(cfg)) return null;
    const rows = computeClientPlannedResources(runtimeVal, dbPlacement, regionVal);
    const from = cfg.type_codes[kind] || DEFAULT_TYPE_CODES[kind];
    const to = editedAbbreviation(rows.find(r => r.key === key)?.rule_name || "", edited, from, !UNHYPHENATED_KEYS.has(key));
    const count = rows.filter(r => r.key !== key && TYPE_CODE_KEYS[kind].includes(r.key) && r.source !== "override").length;
    if (!to || count === 0 || keptAbbreviations.has(`${key}:${to}`)) return null;
    return { key, kind, from, to, count };
  }
  function buildAbbreviationOffer(offer, runtimeVal, dbPlacement, regionVal) {
    const box = document.createElement("div");
    box.className = "naming-abbr-offer";
    box.setAttribute("role", "status");
    const msg = document.createElement("span");
    msg.textContent = text("namingAbbrOffer")(offer.from, offer.to, offer.count);
    const button = (label, action) => {
      const btn = document.createElement("button");
      btn.type = "button";
      btn.className = "link-btn";
      btn.textContent = text(label);
      btn.addEventListener("click", () => {
        abbreviationOffer = null;
        action();
        btn.blur();
        renderTelemetryAndArch();
        controls();
        $("naming-preview-body")?.querySelector(`input[data-resource-key="${escapeAttrValue(offer.key)}"]`)?.focus();
      });
      return btn;
    };
    box.append(msg, button("namingAbbrApply", () => {
      const input = $(`tc-${offer.kind}`);
      if (input) input.value = offer.to;
      // Names that the rule now makes are no longer manual edits.
      for (const r of computeClientPlannedResources(runtimeVal, dbPlacement, regionVal)) {
        if (TYPE_CODE_KEYS[offer.kind].includes(r.key) && namingOverrides[r.key] === r.rule_name) delete namingOverrides[r.key];
      }
    }), button("namingAbbrKeep", () => { keptAbbreviations.add(`${offer.key}:${offer.to}`); }));
    return box;
  }
  function syncAbbreviationFields(rows, isCustomMode) {
    const card = $("naming-abbr");
    if (!card) return;
    card.hidden = !isCustomMode;
    qsa("[data-abbr-field]").forEach(field => {
      const kind = field.getAttribute("data-abbr-field");
      field.hidden = !rows.some(r => TYPE_CODE_KEYS[kind]?.includes(r.key));
    });
  }
  function renderNamingTableRows(rows, fixedResources, runtimeVal, dbPlacement, regionVal, fromServer, whitelistManifest) {
    const wl = whitelistManifest || lastServerPreview?.whitelist || status?.guided_profile?.network_whitelist || null;
    const epMap = (wl && wl.resource_endpoints && typeof wl.resource_endpoints === "object") ? wl.resource_endpoints : {};
    const tbody = $("naming-preview-body");
    if ($("naming-preview-count")) {
      setText("naming-preview-count", locale === "ko" ? `${rows.length}개 리소스` : `${rows.length} resources`);
    }
    if ($("naming-preview-sync-note")) {
      setText("naming-preview-sync-note", fromServer
        ? (locale === "ko" ? "서버 ARM 규칙 검증됨" : "Verified by server ARM rules")
        : "");
    }
    const rgRow = rows.find(r => r.key === "resource_group");
    const vnetRow = rows.find(r => r.key === "vnet");
    const acrRow = rows.find(r => r.key === "acr");
    const appRow = rows.find(r => r.key === "ca_console") || rows.find(r => r.key === "aks_cluster");
    if ($("org-prefix-live-summary")) {
      const parts = [];
      if (rgRow) parts.push(`RG: ${rgRow.name}`);
      if (vnetRow) parts.push(`VNet: ${vnetRow.name}`);
      else parts.push(`VNet: ${computeDefaultVnetName(runtimeVal, regionVal)}`);
      if (acrRow) parts.push(`ACR: ${acrRow.name}`);
      if (appRow) parts.push(`${runtimeVal === "container-apps" ? "App" : "AKS"}: ${appRow.name}`);
      setText("org-prefix-live-summary", `${parts.join(" · ")} (${locale === "ko" ? `총 ${rows.length}개` : `${rows.length} total`})`);
    }
    const fixedEl = $("naming-fixed-note");
    if (fixedEl) {
      if (Array.isArray(fixedResources) && fixedResources.length > 0) {
        const items = fixedResources.map(f => `${f.name} — ${(locale === "ko" && f.reason_ko) ? f.reason_ko : (f.reason || "")}`);
        fixedEl.textContent = (locale === "ko" ? "고정 Azure 예약 리소스: " : "Fixed Azure-reserved resource: ") + items.join(" / ");
        fixedEl.hidden = false;
      } else {
        fixedEl.hidden = true;
      }
    }
    if (!tbody || tbody.contains(document.activeElement)) return;
    tbody.replaceChildren(...rows.map(r => {
      const tr = document.createElement("tr");
      const tdLbl = document.createElement("td");
      const cell = document.createElement("div");
      cell.className = "naming-res-cell";
      const mainLbl = document.createElement("span");
      mainLbl.textContent = locale === "ko" ? (r.label_ko || r.label || r.key) : (r.label || r.key);
      const meta = document.createElement("span");
      meta.className = "naming-res-meta";
      meta.textContent = r.key;
      if (r.global_unique) {
        const gTag = document.createElement("span");
        gTag.className = "naming-global-tag";
        gTag.textContent = text("globalTag");
        meta.appendChild(gTag);
      }
      cell.append(mainLbl, meta);
      const epInfo = epMap[r.key];
      if (epInfo && (epInfo.fqdn || epInfo.ports)) {
        const epRow = document.createElement("span");
        epRow.className = "naming-endpoint-hint";
        if (epInfo.via_pe) {
          const peTag = document.createElement("span");
          peTag.className = "naming-pe-pill";
          peTag.textContent = "PE";
          epRow.appendChild(peTag);
        }
        const epTxt = document.createElement("span");
        epTxt.textContent = [epInfo.ports, epInfo.fqdn].filter(Boolean).join(" · ");
        epRow.appendChild(epTxt);
        cell.appendChild(epRow);
      }
      tdLbl.appendChild(cell);

      const tdInp = document.createElement("td");
      const inp = document.createElement("input");
      inp.type = "text";
      inp.className = "naming-row-input";
      inp.setAttribute("data-resource-key", r.key);
      inp.value = r.name;
      inp.setAttribute("aria-invalid", r.valid ? "false" : "true");
      inp.spellcheck = false;
      inp.autocomplete = "off";
      const maxLen = r.max_len || MAX_LEN_BY_KEY[r.key] || 64;
      const tdLen = document.createElement("td");
      const updateLenCell = (val) => {
        tdLen.className = `naming-len-cell${val.length > maxLen ? " is-over" : ""}`;
        tdLen.textContent = `${val.length}/${maxLen}`;
      };
      updateLenCell(r.name || "");
      inp.addEventListener("input", () => {
        namingTouched = true;
        const val = inp.value.trim();
        if (val) namingOverrides[r.key] = val; else delete namingOverrides[r.key];
        if (r.key === "resource_group" && $("resource-group")) { $("resource-group").value = val; rgManuallyEdited = Boolean(val); }
        if (r.key === "vnet" && $("vnet-name")) { $("vnet-name").value = val; vnetManuallyEdited = Boolean(val); }
        updateLenCell(val);
        const nextRows = computeClientPlannedResources(runtimeVal, dbPlacement, regionVal);
        for (const nr of nextRows) {
          const rowInp = tbody.querySelector(`input[data-resource-key="${escapeAttrValue(nr.key)}"]`);
          const trEl = rowInp?.closest("tr");
          const rowStat = trEl?.lastElementChild;
          if (rowInp) rowInp.setAttribute("aria-invalid", nr.valid ? "false" : "true");
          if (rowStat) {
            rowStat.className = nr.valid ? "naming-status-ok" : "naming-status-err";
            rowStat.textContent = nr.valid ? "✓ OK" : ((nr.duplicate || nr.error === "duplicate_resource_name") ? (locale === "ko" ? "중복 이름" : "Duplicate") : (locale === "ko" ? "규칙 오류" : "Invalid"));
          }
        }
        if ($("naming-reset-overrides")) $("naming-reset-overrides").hidden = Object.keys(namingOverrides).length === 0;
        scheduleServerNamingPreview(runtimeVal, dbPlacement, regionVal);
        scheduleGlobalNames(nextRows);
        syncGlobalNamesUi();
        controls();
      });
      tdInp.appendChild(inp);
      inp.addEventListener("change", () => {
        tbody.querySelectorAll(".naming-abbr-offer").forEach(el => el.remove());
        abbreviationOffer = findAbbreviationOffer(r.key, runtimeVal, dbPlacement, regionVal);
        if (abbreviationOffer) tdInp.appendChild(buildAbbreviationOffer(abbreviationOffer, runtimeVal, dbPlacement, regionVal));
      });
      if (abbreviationOffer?.key === r.key) {
        abbreviationOffer = findAbbreviationOffer(r.key, runtimeVal, dbPlacement, regionVal);
        if (abbreviationOffer) tdInp.appendChild(buildAbbreviationOffer(abbreviationOffer, runtimeVal, dbPlacement, regionVal));
      }

      const tdStat = document.createElement("td");
      tdStat.className = r.valid ? "naming-status-ok" : "naming-status-err";
      tdStat.textContent = r.valid ? "✓ OK" : ((r.duplicate || r.error === "duplicate_resource_name") ? (locale === "ko" ? "중복 이름" : "Duplicate") : (locale === "ko" ? "규칙 오류" : "Invalid"));
      tr.append(tdLbl, tdInp, tdLen, tdStat);
      return tr;
    }));
  }
  function updatePresetButtonsUi(cfg) {
    const hasTpl = Object.keys(cfg.templates).length > 0;
    const isCustom = hasCustomPatternInputs(cfg);
    if (!isCustom) namingPresetState = "caf";
    else if (hasTpl || namingPresetState === "template") namingPresetState = "template";
    else namingPresetState = "org";
    qsa("button[data-naming-preset]").forEach(btn => {
      btn.classList.toggle("is-active", btn.getAttribute("data-naming-preset") === namingPresetState);
    });
    const modeBadge = $("org-prefix-mode-badge");
    if (modeBadge) {
      if (!isCustom) {
        modeBadge.dataset.mode = "auto";
        modeBadge.textContent = text("namingBadgeCaf");
      } else {
        modeBadge.dataset.mode = "custom";
        const tag = cfg.org_code || (hasTpl
          ? (locale === "ko" ? "템플릿" : "Template")
          : (locale === "ko" ? "사용자 지정" : "Custom"));
        modeBadge.textContent = locale === "ko" ? `커스텀 · ${tag}` : `Custom · ${tag}`;
      }
    }
  }
  function syncNamingPreview(runtimeVal, dbPlacement, regionVal) {
    const isHub = getSelectedInstallTarget() === "lifecycle-hub";
    if (isHub) {
      syncVnetFields(runtimeVal, regionVal, "");
      syncNetworkAccessUi();
      renderNetworkWhitelistCard("step2-whitelist-card", lastServerPreview?.whitelist || status?.guided_profile?.network_whitelist || null, "step2-wl-summary-pills");
      scheduleServerNamingPreview(runtimeVal, dbPlacement, regionVal);
      if ($("naming-error")) { $("naming-error").hidden = true; $("naming-error").textContent = ""; }
      return;
    }
    syncNamingFromServer();
    syncNamesRestored();
    const cfg = readNamingConfigFromUi();
    const isCustomMode = hasCustomPatternInputs(cfg);
    updatePresetButtonsUi(cfg);
    if ($("naming-custom-fields")) $("naming-custom-fields").hidden = !isCustomMode;
    if ($("naming-templates-disclosure")) $("naming-templates-disclosure").hidden = !isCustomMode;
    if ($("naming-typecodes-disclosure")) $("naming-typecodes-disclosure").hidden = !isCustomMode;
    if ($("naming-reset-overrides")) $("naming-reset-overrides").hidden = Object.keys(cfg.overrides).length === 0;
    const rows = computeClientPlannedResources(runtimeVal, dbPlacement, regionVal);
    syncAbbreviationFields(rows, isCustomMode);
    const rgRow = rows.find(r => r.key === "resource_group");
    if (rgRow && $("resource-group")) {
      const autoDefault = computeDefaultResourceGroup(runtimeVal, regionVal);
      const isCustomRg = rgRow.source === "override";
      $("resource-group").placeholder = autoDefault;
      if (!rgManuallyEdited && !rgInputFocused && document.activeElement !== $("resource-group")) {
        $("resource-group").value = rgRow.name;
        if ($("guided-rg")) setText("guided-rg", rgRow.name);
        if ($("rail-rg-val")) setText("rail-rg-val", rgRow.name);
        if ($("rg-mode-badge")) {
          const modeKey = isCustomRg ? "rgModeCustom" : "rgModeAuto";
          $("rg-mode-badge").dataset.mode = isCustomRg ? "custom" : "auto";
          $("rg-mode-badge").dataset.i18n = modeKey;
          $("rg-mode-badge").textContent = text(modeKey);
        }
        if ($("rg-reset-btn")) $("rg-reset-btn").hidden = !isCustomRg;
      }
    }
    const vnetRow = rows.find(r => r.key === "vnet");
    // The name of the VNet field is not its own default.
    const plannedVnetName = vnetRow
      ? (submittedVnetName() ? vnetRow.rule_name : vnetRow.name)
      : (isCustomMode
        ? composeDelimited([cfg.prefix, cfg.org_code, cfg.system_code || "fdai", cfg.type_codes.vnet || "vnet", cfg.env_code, cfg.workload_code, cfg.mgmt_code, cfg.zone_code, cfg.postfix], cfg.delimiter || "-")
        : computeDefaultVnetName(runtimeVal, regionVal));
    syncVnetFields(runtimeVal, regionVal, plannedVnetName);
    syncNetworkAccessUi();
    syncObserveUi();
    syncAiModelUi();
    const isAca = runtimeVal === "container-apps";
    const isSelfPg = dbPlacement !== "postgres-flex";
    const defaultFixed = (isAca && isSelfPg)
      ? [{ name: "privatelink.file.core.windows.net", reason: "Azure-reserved Private Link DNS zone (cannot be customized)", reason_ko: "Azure 예약 Private Link DNS 영역 이름 (변경 불가)" }]
      : [];
    renderNamingTableRows(rows, defaultFixed, runtimeVal, dbPlacement, regionVal, false);
    renderNetworkWhitelistCard("step2-whitelist-card", lastServerPreview?.whitelist || status?.guided_profile?.network_whitelist || null, "step2-wl-summary-pills");
    scheduleServerNamingPreview(runtimeVal, dbPlacement, regionVal);
    scheduleGlobalNames(rows);
    syncGlobalNamesUi();
    const tokenError = $("naming-token-error");
    if (tokenError) {
      // Say it beside the field that is wrong. The other names only repeat the wrong part.
      const naming = readNamingConfigFromUi();
      const wrong = [["naming-org", naming.org_code, 12], ["naming-system", naming.system_code, 12], ["naming-env", naming.env_code, 8]]
        .filter(([id, value, max]) => {
          const bad = !isValidNamingToken(value, max, false);
          $(id)?.setAttribute("aria-invalid", String(bad));
          return bad;
        })
        .map(([id]) => qs(`label[for="${id}"]`)?.textContent || id);
      tokenError.hidden = wrong.length === 0;
      tokenError.textContent = wrong.length ? text("namingTokenInvalid")(wrong.join(", ")) : "";
    }
    const errEl = $("naming-error");
    if (errEl) {
      const ok = isNamingValidNow();
      errEl.hidden = ok;
      errEl.textContent = ok ? "" : text("invalidPlannedNames");
    }
  }
  function isValidResourceGroup(raw) {
    const trimmed = String(raw || "").trim();
    if (!trimmed) return true;
    if (trimmed.length > 90 || trimmed.endsWith(".") || trimmed.includes("..")) return false;
    return /^[A-Za-z0-9][A-Za-z0-9._()-]{0,89}$/.test(trimmed);
  }
  function isValidResourceTagsClient(raw, requireNonEmpty = false) {
    const trimmed = String(raw || "").trim();
    if (!trimmed) return !requireNonEmpty;
    const parts = trimmed.split(/[,;\r\n]+/).map(s => s.trim()).filter(Boolean);
    if (parts.length === 0) return !requireNonEmpty;
    if (parts.length > 50) return false;
    for (const part of parts) {
      const eq = part.indexOf("=");
      if (eq <= 0) return false;
      const key = part.slice(0, eq).trim();
      const val = part.slice(eq + 1).trim();
      if (!key || !val || key.length > 128 || val.length > 256) return false;
      if (key.startsWith("-") || /[<>%&\\?/=]/.test(key)) return false;
    }
    return true;
  }
  function setTagKeyValueInTemplate(existingRaw, targetKey, newValue) {
    const entries = [];
    String(existingRaw || "").split(/[,;\r\n]+/).map(s => s.trim()).filter(Boolean).forEach(part => {
      const eq = part.indexOf("=");
      const key = (eq >= 0 ? part.slice(0, eq) : part).trim();
      const val = eq >= 0 ? part.slice(eq + 1).trim() : "";
      if (key) {
        const keyLow = key.toLowerCase();
        const existing = entries.find(e => e.keyLow === keyLow);
        if (existing) {
          existing.val = val;
        } else {
          entries.push({ key, keyLow, val });
        }
      }
    });
    const k = String(targetKey || "").trim();
    if (k) {
      const kLow = k.toLowerCase();
      const existing = entries.find(e => e.keyLow === kLow);
      if (existing) {
        existing.key = k;
        existing.val = String(newValue || "").trim();
      } else {
        entries.push({ key: k, keyLow: kLow, val: String(newValue || "").trim() });
      }
    }
    return entries.map(e => `${e.key}=${e.val || ""}`).join(", ");
  }
  function mergeTagKeysIntoTemplate(existingRaw, requiredKeys) {
    const entries = [];
    String(existingRaw || "").split(/[,;\r\n]+/).map(s => s.trim()).filter(Boolean).forEach(part => {
      const eq = part.indexOf("=");
      const key = (eq >= 0 ? part.slice(0, eq) : part).trim();
      const val = eq >= 0 ? part.slice(eq + 1).trim() : "";
      if (key) {
        const keyLow = key.toLowerCase();
        const existing = entries.find(e => e.keyLow === keyLow);
        if (existing) {
          existing.val = val;
        } else {
          entries.push({ key, keyLow, val });
        }
      }
    });
    (requiredKeys || []).forEach(k => {
      const key = String(k || "").trim();
      const keyLow = key.toLowerCase();
      if (key && !entries.some(e => e.keyLow === keyLow)) {
        entries.push({ key, keyLow, val: "" });
      }
    });
    return entries.map(e => `${e.key}=${e.val || ""}`).join(", ");
  }
  function formatTagsMap(tagsObj) {
    if (!tagsObj || typeof tagsObj !== "object" || Array.isArray(tagsObj)) return "";
    return Object.entries(tagsObj)
      .filter(([k, v]) => typeof k === "string" && k.trim() && typeof v === "string" && v.trim())
      .map(([k, v]) => `${k.trim()}=${v.trim()}`)
      .join(", ");
  }
  function syncGuidedProfileControls() {
    const profile = status?.guided_profile;
    if (!profile) return;
    let targetChanged = false;
    if (!installTargetManuallyEdited && (profile.install_target === "lifecycle-hub" || profile.install_target === "console")) {
      const targetRadio = qs(`input[name="install-target"][value="${escapeAttrValue(profile.install_target)}"]`);
      if (targetRadio && !targetRadio.checked) {
        targetRadio.checked = true;
        targetChanged = true;
      }
    }
    if (!runtimeManuallyEdited && (profile.runtime_platform === "aks" || profile.runtime_platform === "container-apps")) {
      applyRuntimePlatform(profile.runtime_platform);
    }
    if (!dbManuallyEdited) {
      const srvDbMode = dbModeFromPlacement(profile.database_placement);
      if (srvDbMode) applyDatabaseMode(srvDbMode);
    }
    if (!editionManuallyEdited && typeof profile.edition === "string" && profile.edition && $("edition-select")) {
      const sel = $("edition-select");
      if (document.activeElement !== sel && Array.from(sel.options).some(opt => opt.value === profile.edition)) {
        sel.value = profile.edition;
      }
    }
    if (targetChanged) {
      syncInstallTargetUi();
    }
  }
  // The restored names are the names of FDAI.
  function syncNamesRestored() {
    if ($("names-restored")) $("names-restored").hidden = status?.guided_profile?.names_restored !== true || getSelectedInstallTarget() === "lifecycle-hub";
  }
  function getSelectedInstallTarget() {
    return qs('input[name="install-target"]:checked')?.value || "console";
  }
  function syncInstallTargetUi() {
    const target = getSelectedInstallTarget();
    const isHub = target === "lifecycle-hub";
    if ($("card-target-console")) $("card-target-console").classList.toggle("is-selected", !isHub);
    if ($("card-target-hub")) $("card-target-hub").classList.toggle("is-selected", isHub);
    if ($("console-runtime-field")) $("console-runtime-field").hidden = isHub;
    if ($("console-edition-field")) $("console-edition-field").hidden = isHub;
    if ($("console-entra-app-id-field")) $("console-entra-app-id-field").hidden = isHub;
    if ($("observe-scope-field")) $("observe-scope-field").hidden = isHub;
    if ($("ai-model-field")) $("ai-model-field").hidden = isHub;
    if ($("vnet-name-field")) $("vnet-name-field").hidden = false;
    if ($("vnet-cidr-field")) $("vnet-cidr-field").hidden = false;
    if ($("network-access-field")) $("network-access-field").hidden = false;
    if ($("org-prefix-card")) $("org-prefix-card").hidden = isHub;
    if ($("hub-entra-config-card")) $("hub-entra-config-card").hidden = !isHub;
    // The Console edition, its owner and its release do not apply to the always-on Hub.
    if ($("group-access")) $("group-access").closest("section").hidden = isHub;
    if ($("release-version-field")) $("release-version-field").hidden = isHub;
    if ($("rail-edition-val")) $("rail-edition-val").parentElement.hidden = isHub;
    syncNamesRestored();
    if (isHub) {
      const acaRadio = qs('input[name="runtime-platform"][value="container-apps"]');
      if (acaRadio && !acaRadio.checked) acaRadio.checked = true;
    }
    const dbSelfTitle = $("card-db-self-hosted")?.querySelector("strong");
    const dbSelfDesc = $("card-db-self-hosted")?.querySelector(".seg-card-desc");
    if (dbSelfTitle && dbSelfDesc) {
      if (isHub) {
        dbSelfTitle.textContent = locale === "ko" ? "Azure Files 내구성 상태 (/state, 단일 복제본)" : "Azure Files durable state (/state, single replica)";
        dbSelfDesc.textContent = locale === "ko" ? "PostgreSQL 서버 없이 Azure Files 마운트로 빠르게 상시 Hub를 운영합니다(저비용·기본값)." : "Runs always-on Hub on a private Azure Files mount without provisioning a PostgreSQL server (low-cost default).";
      } else {
        dbSelfTitle.textContent = text("dbSelfHostedTitle");
        dbSelfDesc.textContent = text("dbSelfHostedDesc");
      }
    }
    syncResourceGroupField(qs('input[name="runtime-platform"]:checked')?.value || "container-apps", resolveActiveRegion());
  }
  function computeDefaultResourceGroup(runtimeVal, regionVal) {
    if (getSelectedInstallTarget() === "lifecycle-hub") {
      const regShort = regionShortClient(regionVal);
      const srvDefault = status?.guided_profile?.default_resource_group;
      if (typeof srvDefault === "string" && /^rg-fdai-hub-/.test(srvDefault.trim())) {
        const m = srvDefault.trim().match(/^rg-fdai-hub-[a-z0-9]+(-[a-f0-9]{6})?$/);
        if (m) return `rg-fdai-hub-${regShort}${m[1] || ""}`;
      }
      return `rg-fdai-hub-${regShort}`;
    }
    const rtSlug = runtimeVal === "container-apps" ? "aca" : "aks";
    const regSlug = String(regionVal || "koreacentral").trim().toLowerCase() || "koreacentral";
    const srvDefault = status?.guided_profile?.default_resource_group;
    if (typeof srvDefault === "string" && srvDefault.trim()) {
      const m = srvDefault.match(/^rg-fdai-(aca|aks)-([a-z0-9]+)(-[a-f0-9]{6})?$/);
      if (m) {
        return `rg-fdai-${rtSlug}-${regSlug}${m[3] || ""}`;
      }
      if (status?.guided_profile?.runtime_platform === runtimeVal && status?.guided_profile?.region === regSlug) {
        return srvDefault.trim();
      }
    }
    return `rg-fdai-${rtSlug}-${regSlug}`;
  }
  // Only a name that the operator entered is kept. A name that the naming rules generated follows them.
  function serverCustomResourceGroup() {
    return rgResetToAuto ? "" : String(selectedTargetNames()?.resource_group || "").trim();
  }
  function getEffectiveResourceGroup(runtimeVal, regionVal) {
    const autoDefault = computeDefaultResourceGroup(runtimeVal, regionVal);
    const input = $("resource-group");
    const raw = input ? input.value.trim() : "";
    if (rgManuallyEdited && raw && raw !== autoDefault) {
      return { value: raw, mode: "custom", autoDefault };
    }
    const srvCustom = serverCustomResourceGroup();
    if (!rgManuallyEdited && !rgInputFocused && srvCustom) {
      return { value: srvCustom, mode: "custom", autoDefault };
    }
    return { value: autoDefault, mode: "auto", autoDefault };
  }
  function syncResourceGroupField(runtimeVal, regionVal) {
    const input = $("resource-group");
    const badge = $("rg-mode-badge");
    const resetBtn = $("rg-reset-btn");
    const errEl = $("rg-error");
    const autoDefault = computeDefaultResourceGroup(runtimeVal, regionVal);
    if (!selectedTargetNames()?.resource_group) {
      rgResetToAuto = false;
    }
    if (input) {
      input.placeholder = autoDefault;
      if (!rgManuallyEdited && !rgInputFocused && document.activeElement !== input) {
        input.value = serverCustomResourceGroup() || autoDefault;
      }
      const currentVal = input.value.trim();
      const valid = isValidResourceGroup(currentVal);
      input.setAttribute("aria-invalid", valid ? "false" : "true");
      input.setAttribute("aria-describedby", valid ? "rg-help" : "rg-help rg-error");
      if (errEl) {
        errEl.hidden = valid;
        errEl.textContent = valid ? "" : text("invalidResourceGroup");
      }
      const isCustom = Boolean(currentVal && currentVal !== autoDefault);
      if (badge) {
        badge.dataset.mode = isCustom ? "custom" : "auto";
        const key = isCustom ? "rgModeCustom" : "rgModeAuto";
        badge.dataset.i18n = key;
        badge.textContent = text(key);
      }
      if (resetBtn) resetBtn.hidden = !isCustom;
    }
    const eff = getEffectiveResourceGroup(runtimeVal, regionVal);
    if ($("rail-rg-val")) setText("rail-rg-val", eff.value);
    if ($("guided-rg")) setText("guided-rg", eff.value);
    return eff;
  }
  let liveReleasesFetched = false;
  let liveReleasesList = [];
  let userPickedReleaseVersion = false;
  function compareSemverClient(a, b) {
    const parse = (raw) => {
      const s = String(raw || "").trim().replace(/^v/i, "");
      const [core, pre = ""] = s.split("-", 2);
      const parts = core.split(".").map(n => Number.parseInt(n, 10));
      if (parts.length !== 3 || parts.some(n => !Number.isFinite(n))) return null;
      return { maj: parts[0], min: parts[1], pat: parts[2], pre };
    };
    const pa = parse(a);
    const pb = parse(b);
    if (pa && pb) {
      if (pa.maj !== pb.maj) return pa.maj - pb.maj;
      if (pa.min !== pb.min) return pa.min - pb.min;
      if (pa.pat !== pb.pat) return pa.pat - pb.pat;
      if (!pa.pre && !pb.pre) return 0;
      if (!pa.pre) return 1;
      if (!pb.pre) return -1;
      return pa.pre < pb.pre ? -1 : pa.pre > pb.pre ? 1 : 0;
    }
    return String(a || "").localeCompare(String(b || ""));
  }
  function getMergedAvailableReleases() {
    const byId = new Map();
    const addList = (arr) => {
      if (!Array.isArray(arr)) return;
      for (const r of arr) {
        if (!r || !r.release_id) continue;
        const id = String(r.release_id).trim();
        if (!id) continue;
        const chs = Array.isArray(r.channels) ? r.channels.map(String) : [];
        const existing = byId.get(id);
        if (existing) {
          existing.channels = Array.from(new Set([...existing.channels, ...chs]));
        } else {
          byId.set(id, { ...r, release_id: id, channels: chs });
        }
      }
    };
    addList(status?.available_releases);
    addList(liveReleasesList);
    return Array.from(byId.values()).sort((a, b) => compareSemverClient(b.release_id, a.release_id));
  }
  function getSelectedReleaseInfo() {
    const sel = $("release-version-select");
    const ver = (sel && sel.value) ? sel.value.trim() : "";
    const list = getMergedAvailableReleases();
    const found = list.find(r => r.release_id === ver) || null;
    const qCh = (initialQuery.get("channel") || "").trim().toUpperCase();
    let ch = "";
    if (found && Array.isArray(found.channels) && found.channels.length > 0) {
      if (qCh && found.channels.includes(qCh)) ch = qCh;
      else if (found.channels.includes("RELEASE")) ch = "RELEASE";
      else if (found.channels.includes("RELEASE_CANDIDATE")) ch = "RELEASE_CANDIDATE";
      else ch = found.channels[0];
    } else if (qCh) {
      ch = qCh;
    }
    return { version: ver, channel: ch };
  }
  function syncReleaseVersionSelect() {
    const sel = $("release-version-select");
    const list = getMergedAvailableReleases();
    const askedRel = (initialQuery.get("release") || "").trim().replace(/^v/i, "");
    const qRel = /^\d+\.\d+\.\d+([+-][A-Za-z0-9.-]+)?$/.test(askedRel) ? askedRel : "";
    const srvVer = (status?.guided_profile?.release_version || "").trim().replace(/^v/i, "");
    const prevVal = sel ? sel.value : "";
    const desired = userPickedReleaseVersion ? prevVal : (qRel || srvVer || (list[0]?.release_id || ""));
    if (sel) {
      const opts = [];
      const seen = new Set();
      if (qRel && !list.some(r => r.release_id === qRel)) {
        const opt = document.createElement("option");
        opt.value = qRel;
        const qCh = (initialQuery.get("channel") || "").trim();
        opt.textContent = qCh ? `v${qRel} [${qCh}]` : `v${qRel}`;
        opts.push(opt);
        seen.add(qRel);
      }
      list.forEach((r, idx) => {
        if (seen.has(r.release_id)) return;
        seen.add(r.release_id);
        const opt = document.createElement("option");
        opt.value = r.release_id;
        const chTags = (r.channels || []).map(c => c === "RELEASE_CANDIDATE" ? "RC" : c).join(" · ");
        const latestTag = idx === 0 ? (locale === "ko" ? " (최신)" : " (Latest)") : "";
        opt.textContent = chTags ? `v${r.release_id}${latestTag} [${chTags}]` : `v${r.release_id}${latestTag}`;
        opts.push(opt);
      });
      const autoOpt = document.createElement("option");
      autoOpt.value = "";
      autoOpt.textContent = text("releaseVersionLatest");
      opts.push(autoOpt);
      sel.replaceChildren(...opts);
      if (desired && seen.has(desired)) {
        sel.value = desired;
      } else if (list.length > 0 && !userPickedReleaseVersion) {
        sel.value = list[0].release_id;
      } else {
        sel.value = desired && seen.has(desired) ? desired : "";
      }
    }
    const chosen = getSelectedReleaseInfo();
    if ($("guided-catalog-release")) {
      if (chosen.version) {
        setText("guided-catalog-release", chosen.channel ? `v${chosen.version} [${chosen.channel}]` : `v${chosen.version}`);
      } else {
        setText("guided-catalog-release", text("releaseVersionLatest"));
      }
    }
  }
  async function loadLiveReleasesOnce() {
    if (liveReleasesFetched || destroyed || !connected) return;
    liveReleasesFetched = true;
    const res = await request("releases").catch(() => null);
    if (destroyed) return;
    if (Array.isArray(res?.available_releases) && res.available_releases.length > 0) {
      liveReleasesList = res.available_releases;
      syncReleaseVersionSelect();
      return;
    }
    // The page keeps the releases that it knows, and asks again while it is open.
    window.setTimeout(() => { liveReleasesFetched = false; loadLiveReleasesOnce(); }, 30000);
  }
  function renderTelemetryAndArch() {
    const tel = status?.telemetry || null;
    const profile = status?.guided_profile || null;
    const reviewTarget = status?.review?.target || null;
    const formEditable = !$("configuration-fields")?.disabled;
    const checkedRuntime = qs('input[name="runtime-platform"]:checked')?.value || "container-apps";
    const checkedDbMode = qs('input[name="database-mode"]:checked')?.value || defaultDbModeForRuntime(checkedRuntime);
    const runtimeVal = formEditable ? checkedRuntime : (reviewTarget?.runtime_platform || tel?.runtime_platform || checkedRuntime);
    const regionVal = resolveActiveRegion();
    syncRegionSelect(regionVal);
    const account = status?.accounts?.[0] || null;
    const subscription = targetSubscription();
    const subscriptionLabel = subscription ? (subscription.name || subscription.id) : text("notConnected");
    syncTargetSubscriptionSelect();
    const runtimeLabel = runtimeVal === "container-apps" ? "ACA" : "AKS";
    const activeDbPlacement = formEditable
      ? (checkedDbMode === "self-hosted" ? (runtimeVal === "container-apps" ? "postgres-aca" : "postgres-aks") : "postgres-flex")
      : (reviewTarget?.database_placement || profile?.database_placement || (runtimeVal === "container-apps" ? "postgres-aca" : "postgres-flex"));
    const isHub = getSelectedInstallTarget() === "lifecycle-hub";
    const dbLabel = isHub && activeDbPlacement !== "postgres-flex"
      ? (locale === "ko" ? "Azure Files (/state)" : "Azure Files (/state)")
      : formatDbShort(activeDbPlacement, locale);
    const dbHeaderLabel = activeDbPlacement === "postgres-flex"
      ? dbLabel
      : (isHub ? "Azure Files" : (locale === "ko" ? "자체 호스팅 PG" : "Self-hosted PG"));
    if ($("guided-database")) {
      setText("guided-database", activeDbPlacement === "postgres-flex" ? text("dbPostgresFlex") : dbLabel);
    }
    syncResourceGroupField(runtimeVal, regionVal);
    syncNamingPreview(runtimeVal, activeDbPlacement, regionVal);
    const archTag = isHub ? `Lifecycle Hub · ${dbHeaderLabel}` : `${runtimeLabel} · ${dbHeaderLabel}`;
    if ($("header-arch-tag")) setText("header-arch-tag", archTag);
    const verEl = $("header-hub-version");
    if (verEl) {
      const verLabel = status?.hub_build_label || (status?.hub_version ? `v${status.hub_version}` : "");
      verEl.hidden = !verLabel;
      if (verLabel) {
        setText("header-hub-version", verLabel);
        const tipParts = [];
        if (status?.hub_version) tipParts.push(`v${status.hub_version}`);
        if (status?.hub_git_sha) tipParts.push(`commit ${status.hub_git_sha}`);
        if (status?.hub_built_at) tipParts.push(`built ${status.hub_built_at}`);
        if (status?.hub_revision) tipParts.push(`rev ${status.hub_revision}`);
        verEl.title = tipParts.join(" · ") || verLabel;
      }
    }
    if (onArchChange) onArchChange(archTag);
    if ($("rail-runtime-val")) setText("rail-runtime-val", runtimeLabel);
    if ($("rail-subscription-val")) setText("rail-subscription-val", subscriptionLabel);
    if ($("rail-region-val")) setText("rail-region-val", regionVal);
    if ($("rail-artifact-val")) setText("rail-artifact-val", text("signedImages"));
    if ($("guided-subscription")) {
      setText("guided-subscription", subscription ? formatSubscription(subscription) : text("signInFirst"));
    }
    if ($("guided-region")) setText("guided-region", regionVal);
    if ($("guided-release-hub")) {
      setText("guided-release-hub", profile?.release_hub_url || "https://hub.msfdai.com");
    }
    syncReleaseVersionSelect();
    if ($("guided-cost")) {
      const ceiling = profile?.monthly_cost_ceiling;
      setText("guided-cost", Number.isSafeInteger(ceiling) ? `${ceiling} USD` : text("unavailable"));
    }
    const opPill = $("operator-pill");
    if (opPill) {
      const humanEntra = status?.entra_session?.principal && !isManagedIdentityPrincipal(status.entra_session.principal)
        ? status.entra_session.principal.trim()
        : "";
      const accountIsMi = isManagedIdentityAccount(account) || tel?.is_managed_identity === true;
      const rawUser = humanEntra || tel?.operator_user || account?.user || "";
      const pillIsMi = !humanEntra && (accountIsMi || isManagedIdentityPrincipal(rawUser));
      const displayUser = pillIsMi ? formatAzureIdentityLabel(account, rawUser) : rawUser;
      opPill.hidden = !displayUser;
      opPill.dataset.identityKind = pillIsMi ? "uami" : "user";
      if (displayUser) {
        setText("operator-user", displayUser);
        const opUser = $("operator-user");
        if (opUser) {
          opUser.title = pillIsMi
            ? (locale === "ko"
              ? "Azure 리소스 배포용 VM 관리 ID(UAMI)입니다. 사람 Entra ID 운영자 로그인과 별개입니다."
              : "Azure VM Managed Identity (UAMI) used for resource provisioning, distinct from human Entra ID operator sign-in.")
            : displayUser;
        }
        const initials = pillIsMi ? "MI" : displayUser.slice(0, 2).toUpperCase();
        setText("operator-avatar", initials);
      }
    }
    const perms = tel?.permissions || null;
    const progNow = resolveStageProgress();
    const runActiveOrReady = progNow.currentIdx >= 0 || (status?.phase === "ready" && status?.deployment_ready);
    const entraPhaseCompleted = Boolean(
      runActiveOrReady &&
      progNow.catalog.length >= 8 &&
      [2, 3, 4].every(idx => ["completed", "skipped", "repaired"].includes(progNow.states[idx]))
    );
    const permissionState = (id, state, customLabel = null) => {
      const node = $(id);
      if (!node) return;
      const isVerified = state === "verified" || state === true;
      node.dataset.verified = String(isVerified);
      node.dataset.state = typeof state === "string" ? state : (isVerified ? "verified" : "ready");
      if (customLabel) {
        setText(id, customLabel);
      } else if (isVerified) {
        setText(id, text("permStateVerified"));
      } else if (state === "handoff_required" || state === "handoff") {
        setText(id, text("permStateHandoff"));
      } else if (state === "missing") {
        setText(id, text("permStateMissing"));
      } else {
        setText(id, text("permStateReady"));
      }
    };
    const isSplitMode = Boolean(perms && perms.split_privilege_mode) && !entraPhaseCompleted;
    const connectedUserRaw = account?.user || tel?.operator_user || status?.entra_session?.principal || "";
    const connectedUser = formatAzureIdentityLabel(account, connectedUserRaw);
    const accountConnected = Boolean(connectedUserRaw || account);
    // An earlier check does not count once no account is connected, for example after a reset.
    // A role on one resource group cannot assign the read roles of a wider observation scope.
    const needsWiderRead = perms?.permission_scope === "resource_group" && (status?.guided_profile?.observe_scope || "management-group") !== "rg";
    const allPermissionsVerified = Boolean(
      accountConnected && perms && !needsWiderRead && (
        perms.verified ||
        (
          perms.subscription_role === "verified" &&
          perms.rbac_delegation === "verified" &&
          perms.policy_and_providers === "verified"
        )
      )
    );
    if ($("perm-strip")) {
      $("perm-strip").dataset.connected = String(accountConnected);
      $("perm-strip").dataset.verified = String(allPermissionsVerified || entraPhaseCompleted);
      $("perm-strip").dataset.split = String(isSplitMode);
    }
    if ($("perm-heading")) {
      $("perm-heading").dataset.verified = String(allPermissionsVerified || entraPhaseCompleted);
      const headingKey = entraPhaseCompleted && !perms?.verified
        ? "permStagesPassedHeading"
        : (allPermissionsVerified
          ? "permVerified"
          : (isSplitMode ? "permSplitBadge" : (accountConnected ? (autoConnect ? "permAutoConnected" : "permConnected") : "permRequired")));
      $("perm-heading").dataset.i18n = headingKey;
      setText("perm-heading", text(headingKey));
    }
    const preEntraAppConfigured = Boolean(status?.guided_profile?.console_entra_app_id);
    permissionState(
      "perm-sub-state",
      perms?.verified || entraPhaseCompleted ? "verified" : (perms?.subscription_role || "ready"),
    );
    permissionState(
      "perm-uami-state",
      perms?.verified || entraPhaseCompleted ? "verified" : (perms?.rbac_delegation === "handoff_required" ? "handoff" : (perms?.rbac_delegation || "ready")),
      entraPhaseCompleted ? (locale === "ko" ? "✓ 단계 완료" : "✓ Stage done") : null,
    );
    permissionState(
      "perm-entra-state",
      preEntraAppConfigured || entraPhaseCompleted
        ? "verified"
        : (perms?.verified ? "verified" : (perms?.entra_directory === "handoff_required" ? "handoff" : (perms?.entra_directory || "ready"))),
      entraPhaseCompleted
        ? (locale === "ko" ? "✓ 단계 완료" : "✓ Stage done")
        : preEntraAppConfigured ? (locale === "ko" ? "✓ 사전 App ID 지정됨" : "✓ Pre-provisioned App ID")
          : (!perms?.verified && perms?.entra_directory === "handoff_required" ? (locale === "ko" ? "설치 뒤 안내" : "Guided after setup") : null),
    );
    const totalRp = perms?.total_providers || 12;
    const regRp = perms?.registered_providers || 0;
    const rpUnknown = perms?.policy_and_providers === "unknown";
    permissionState(
      "perm-rp-state",
      perms?.verified ? "verified" : (perms?.policy_and_providers || "ready"),
      perms?.probed
        ? (perms.policy_and_providers === "verified"
            ? (locale === "ko" ? `✓ ${regRp}/${totalRp} 등록됨` : `✓ ${regRp}/${totalRp} RP`)
            : rpUnknown
              ? (locale === "ko" ? "조회 지연 (재확인 필요)" : "Unverified (retry)")
              : (locale === "ko" ? `${regRp}/${totalRp} 등록 (미등록 ${totalRp - regRp}개)` : `${regRp}/${totalRp} RP (${totalRp - regRp} missing)`))
        : null,
    );
    renderRightsGuide(accountConnected && !entraPhaseCompleted ? perms : null, { who: connectedUser, needsWiderRead, appReady: preEntraAppConfigured, machine: account?.is_managed_identity === true });
    renderSignInBlocked(accountConnected);
    if ($("perm-summary-text")) {
      if (entraPhaseCompleted && connectedUser) {
        const curStageObj = progNow.catalog[Math.max(0, progNow.currentIdx)] || progNow.catalog[0];
        const curStageLabel = curStageObj ? (locale === "ko" ? curStageObj.koTitle : curStageObj.enTitle) : "";
        const isStopped = ["failed", "blocked", "interrupted"].includes(status?.phase);
        setText("perm-summary-text", status?.phase === "ready"
          ? (locale === "ko" ? `${connectedUser} · 모든 설치 단계 완료` : `${connectedUser} · All installation stages completed`)
          : isStopped
          ? (locale === "ko"
              ? `${connectedUser} · 권한·DB·Entra 단계는 완료됨${curStageLabel ? ` ('${curStageLabel}' 단계에서 중단)` : ""}`
              : `${connectedUser} · Identity, DB & Entra stages completed${curStageLabel ? ` (stopped at '${curStageLabel}')` : ""}`)
          : (locale === "ko"
              ? `${connectedUser} · 권한·DB·Entra 단계가 완료되어 ${curStageLabel ? `'${curStageLabel}' 단계를` : "후속 단계를"} 진행 중입니다`
              : `${connectedUser} · Identity, DB & Entra stages completed; running ${curStageLabel || "remaining deployment stages"}`));
      } else if (allPermissionsVerified && connectedUser) {
        const entraOk = preEntraAppConfigured || perms?.verified || perms?.entra_directory === "verified";
        setText("perm-summary-text", locale === "ko"
          ? `${connectedUser} · 구독 RBAC · UAMI 위임${entraOk ? " · Entra ID 앱" : ""} · ${regRp}/${totalRp} RP 확인 완료`
          : `${connectedUser} · Subscription RBAC · UAMI delegation${entraOk ? " · Entra ID app" : ""} · ${regRp}/${totalRp} RPs verified`);
      } else if (perms?.probed && connectedUser) {
        const probeDetail = (locale === "ko" && perms.detail_ko) ? perms.detail_ko : (perms.detail || "");
        setText("perm-summary-text", probeDetail ? `${connectedUser} · ${probeDetail}` : connectedUser);
      } else if (connectedUser) {
        setText("perm-summary-text", locale === "ko"
          ? `${connectedUser}으로 연결됨 · 필요한 권한(RBAC · 필수 RP)은 배포 전 사전 점검에서 자동 확인됩니다`
          : `Connected via ${connectedUser} · Required RBAC and Resource Providers are verified automatically during preflight`);
      } else {
        setText("perm-summary-text", text("permSummaryDefault"));
      }
    }
    if ($("console-entra-app-id") && status?.guided_profile?.console_entra_app_id && !$("console-entra-app-id").value) {
      $("console-entra-app-id").value = status.guided_profile.console_entra_app_id;
    }
    syncConsoleOwner();
    syncResourceTags();
  }
  // What works with the rights of the connected account, what does not, and what to ask an administrator for.
  function renderRightsGuide(perms, { who, needsWiderRead, appReady, machine }) {
    const box = $("rights-guide");
    if (!box) return;
    const before = [], later = [], now = [], ask = [];
    if (perms?.probed) {
      const missingRp = Array.isArray(perms.missing_providers) ? perms.missing_providers : [];
      if (perms.subscription_role === "missing") { before.push(text("rightsSubNo")); ask.push(text("askSub")); }
      else if (perms.subscription_role === "verified") now.push(text("rightsSub"));
      if (missingRp.length && !perms.can_register_providers) {
        before.push(text("rightsRpNo")(missingRp.join(", ")));
        ask.push([text("askRp"), ...missingRp.map(name => `az provider register --namespace ${name}`)].join("\n  "));
      } else if (perms.policy_and_providers === "verified") now.push(text("rightsRp"));
      if (perms.rbac_delegation === "handoff_required" || perms.rbac_delegation === "missing") { later.push(text("rightsRoleNo")); ask.push(text("askRole")); }
      else if (perms.rbac_delegation === "verified") {
        now.push(text("rightsRole"));
        if (needsWiderRead) { later.push(text("rightsWide")); ask.push(text("askWide")); }
      }
      if (appReady || perms.entra_directory === "verified") now.push(text("rightsApp"));
      else if (perms.entra_directory === "handoff_required") { later.push(text("rightsAppNo")); ask.push(text(machine ? "askAppMi" : "askApp")); }
      else later.push(text("rightsAppUnknown"));
    }
    box.hidden = before.length + later.length === 0;
    for (const [id, rows] of [["rights-before", before], ["rights-later", later], ["rights-now", now]]) {
      $(id).hidden = rows.length === 0;
      const list = $(id).querySelector("ul");
      if (list.dataset.key === rows.join("\n")) continue;
      list.dataset.key = rows.join("\n");
      list.replaceChildren(...rows.map(row => { const li = document.createElement("li"); li.textContent = row; return li; }));
    }
    $("rights-request").hidden = ask.length === 0;
    const target = targetSubscription();
    setText("rights-request-text", ask.length
      ? [text("askIntro")(who, target ? [target.name, target.id].filter(Boolean).join(" / ") : "-"), ...ask.map((row, i) => `${i + 1}. ${row}`)].join("\n\n") : "");
  }
  // Ways that stay inside a policy that refuses the interactive sign-in. Opens by itself after a refusal.
  let blockedShown = "";
  function renderSignInBlocked(connected) {
    const box = $("signin-blocked");
    if (!box) return;
    box.hidden = connected;
    const refused = status?.error_code === "azure_login_blocked";
    const failed = !connected && (refused || status?.error_code === "azure_login_failed");
    $("signin-blocked-lead").dataset.i18n = refused ? "blockedNow" : "blockedLead";
    setText("signin-blocked-lead", text(refused ? "blockedNow" : "blockedLead"));
    const key = failed ? `${status.error_code}|${status.message}` : "";
    if (key && key !== blockedShown) box.open = true;
    blockedShown = key;
  }
  if ($("rights-request-copy")) {
    $("rights-request-copy").addEventListener("click", () => copyWithFeedback($("rights-request-copy"), $("rights-request-text").textContent));
    $("signin-blocked-copy").addEventListener("click", () => copyWithFeedback($("signin-blocked-copy"),
      text("blockedAskText")(status?.error_code === "azure_login_blocked" ? status.message : "")));
    $("signin-blocked-mi").addEventListener("click", () => {
      const radio = $("card-auth-uami")?.querySelector("input");
      if (!radio) return;
      radio.checked = true;
      radio.dispatchEvent(new Event("change", { bubbles: true }));
      radio.focus();
    });
  }
  // The env tag follows a new environment code until the operator edits the tags. Tags that were saved
  // with this code stay, because a company policy can ask for another value than the code.
  function tagsForEnvCode(tags) {
    const code = ($("naming-env")?.value || "").trim().toLowerCase();
    const saved = (status?.guided_profile?.naming?.env_code || "").trim().toLowerCase();
    if (!namingTouched || !code || code === saved) return tags;
    return tags.replace(/(^|,\s*)env=([^,]*)/, (all, start, value) =>
      ["prd", saved].includes(value.trim()) ? `${start}env=${code}` : all);
  }
  // After the operator edits the tags, an env tag that still equals the previous environment code keeps
  // following the code. An env value that the operator chose stays.
  function followEnvCodeInEditedTags() {
    const code = ($("naming-env")?.value || "").trim().toLowerCase() || "prd";
    const previous = lastEnvCode;
    lastEnvCode = code;
    const tagsInput = $("resource-tags");
    if (!tagsManuallyEdited || !tagsInput || code === previous) return;
    tagsInput.value = tagsInput.value.replace(/(^|[,;\s])env=([^,;\s]*)/, (all, start, value) =>
      value.toLowerCase() === previous ? `${start}env=${code}` : all);
  }
  function syncResourceTags() {
    followEnvCodeInEditedTags();
    const tagsInput = $("resource-tags");
    if (tagsInput && !tagsManuallyEdited && document.activeElement !== tagsInput) {
      const hasSrvField = typeof status?.guided_profile?.resource_tags_text === "string";
      const srvTags = hasSrvField
        ? status.guided_profile.resource_tags_text
        : formatTagsMap(status?.guided_profile?.resource_tags);
      tagsInput.value = tagsForEnvCode(hasSrvField ? srvTags : (srvTags || DEFAULT_RESOURCE_TAGS));
    }
  }
  let stageRenderKey = "";
  // Six dots in two columns, lit one after another. The same mark means "running now" everywhere.
  function activityDots() {
    const dots = document.createElement("span");
    dots.className = "dots6";
    dots.setAttribute("aria-hidden", "true");
    dots.append(...Array.from({ length: 6 }, () => document.createElement("i")));
    return dots;
  }
  function renderProvisionStages() {
    const prog = resolveStageProgress();
    const catalog = prog.catalog || STAGE_CATALOG;
    const total = catalog.length;
    const tel = status?.telemetry || null;
    const timings = prog.timings || (Array.isArray(tel?.stage_timings) ? tel.stage_timings : []);
    const hasRun = prog.currentIdx >= 0 || (status?.phase === "ready" && status?.deployment_ready) || timings.some(t => t && t.start_time);
    const stagesSec = $("stages-section");
    if (stagesSec) stagesSec.hidden = !hasRun;
    const preapplyNote = $("review-preapply-note");
    if (preapplyNote) preapplyNote.hidden = !(status?.phase === "review" && !hasRun);
    const stableTimings = timings.map(t => (t ? {
      start_time: t.start_time,
      end_time: t.end_time,
      duration: t.live_started_at ? "" : t.duration,
      live_started_at: t.live_started_at || "",
    } : null));
    const isLiveElapsed = (status?.phase === "working" || status?.execution?.status === "still_running")
      && Boolean(status?.execution?.started_at)
      && !status?.execution?.finished_at;
    const stableProg = { ...prog, timings: stableTimings, elapsed: isLiveElapsed ? "" : prog.elapsed };
    const effectiveRuntime = tel?.runtime_platform || status?.execution?.runtime_platform || status?.guided_profile?.runtime_platform || "";
    const effectiveRegion = tel?.region || status?.execution?.region || status?.guided_profile?.region || "";
    const runStartIso = tel?.started_at || status?.execution?.started_at || "";
    const runEndIso = tel?.completed_at || status?.execution?.finished_at || "";
    const nextStageKey = JSON.stringify([
      locale,
      status?.phase,
      Boolean(status?.deployment_ready),
      stableProg,
      tel?.total_duration,
      effectiveRegion,
      tel?.ops_rg,
      tel?.dev_rg,
      status?.execution?.resource_group,
      effectiveRuntime,
      status?.target_subscription_id,
      runEstimateScope(status?.execution),
      runStartIso,
      runEndIso,
      runKind(),
    ]);
    if (stageRenderKey === nextStageKey) return;
    stageRenderKey = nextStageKey;
    const at = Math.min(total, Math.max(1, prog.currentIdx + 1));
    const current = catalog[Math.max(0, prog.currentIdx)] || catalog[0];
    setText("stage-progress-step", text("stageOf")(at, total));
    setText("stage-progress-label", locale === "ko" ? current.koTitle : current.enTitle);
    const elapsedStr = isLiveElapsed ? prog.elapsed : (tel?.total_duration || prog.elapsed);
    baseElapsedSeconds = parseDurationToSeconds(elapsedStr);
    baseElapsedObservedMs = observedAt ? observedAt.getTime() : Date.now();
    setText("fact-elapsed", elapsedStr ? text("runElapsed")(spoken(elapsedStr)) : "");
    const meter = $("provision-meter");
    meter.setAttribute("aria-valuemax", String(total));
    meter.setAttribute("aria-valuenow", String(prog.completedCount));
    meter.replaceChildren(...prog.states.map(state => {
      const cell = document.createElement("i");
      cell.dataset.state = ["completed", "skipped", "repaired"].includes(state) ? "done" : ["active", "waiting"].includes(state) ? "now" : "";
      return cell;
    }));
    const summaryText = prog.failedCount > 0
      ? (locale === "ko"
          ? `전체 ${total}단계 중 ${prog.completedCount}단계 완료 · ${prog.failedCount}단계 ${status?.phase === "blocked" ? "조치 필요" : status?.phase === "interrupted" ? "중단" : "실패"} · ${prog.queuedCount}단계 남음`
          : `${prog.completedCount} of ${total} stages completed · ${prog.failedCount} ${status?.phase === "blocked" ? "blocked" : status?.phase === "interrupted" ? "interrupted" : "failed"} · ${prog.queuedCount} remaining`)
      : prog.activeCount > 0
        ? (locale === "ko"
            ? `전체 ${total}단계 중 ${prog.completedCount}단계 완료 · ${prog.activeCount}단계 진행 중 · ${prog.queuedCount}단계 남음`
            : `${prog.completedCount} of ${total} stages completed · ${prog.activeCount} active · ${prog.queuedCount} remaining`)
        : (locale === "ko"
            ? `전체 ${total}단계 중 ${prog.completedCount}단계 완료 · ${prog.queuedCount}단계 남음`
            : `${prog.completedCount} of ${total} stages completed · ${prog.queuedCount} remaining`);
    setText("stages-summary", summaryText);
    const list = $("provision-stages");
    if (!list) return;
    const labels = stageStateLabels[locale === "ko" ? "ko" : "en"];
    const liveInstall = status?.execution?.dry_run === false;
    const estimateScope = runEstimateScope(status?.execution);
    const stopWord = text("runWord")[runKind()] || "";
    list.replaceChildren(...catalog.map((stage, idx) => {
      const st = prog.states[idx], timing = timings[idx] || null;
      const estimate = liveInstall && ["active", "pending"].includes(st) ? stageEstimateSeconds(stage.id, estimateScope) : null;
      const part = (tag, name, value) => {
        const el = document.createElement(tag);
        el.className = name;
        el.textContent = value;
        return el;
      };
      const li = part("li", `provision-stage provision-stage--${st}`, "");
      if (idx === prog.currentIdx) li.setAttribute("aria-current", "step");
      const mark = part("span", "launch-mark", "");
      mark.setAttribute("aria-hidden", "true");
      const time = part("span", "stage-time", "");
      if (timing?.start_time) time.title = `${timing.start_time} ~ ${timing.end_time || "--:--:--"}`;
      const stopped = ["failed", "blocked", "interrupted"].includes(st);
      const dur = stopped || st === "skipped" ? null : timing?.live_started_at ? (timing.duration || "0s") : timing?.duration;
      // A time says that a stage ran. Without one, or for a screen reader, the state is a word.
      time.append(part("span", dur || (estimate !== null && !stopped) ? "sr-only" : "provision-stage-state", (stopped && stopWord) || labels[st] || st));
      if (dur) {
        const dSpan = part("span", "stage-dur", spoken(dur));
        if (timing.live_started_at) dSpan.dataset.startedAt = timing.live_started_at;
        time.append(" ", dSpan);
      }
      if (estimate !== null) {
        const eSpan = part("span", "stage-est", text("estAbout")(roundMinutes(estimate)));
        if (st === "active" && timing?.live_started_at) {
          eSpan.dataset.startedAt = timing.live_started_at;
          eSpan.dataset.seconds = String(estimate);
        }
        time.append(" ", eSpan);
      }
      li.append(mark, part("span", "provision-stage-title", locale === "ko" ? stage.koTitle : stage.enTitle), time);
      return li;
    }));
    updateEstimates();
  }
  function setText(id, value) {
    const el = $(id);
    if (el && el.textContent !== value) el.textContent = value;
  }
  function notice(key, detail = "") {
    const isNew = key !== noticeKey || detail !== noticeDetail;
    noticeKey = key;
    noticeDetail = detail;
    const shown = detail || (key ? text(key) : "");
    $("notice").textContent = shown;
    $("notice").hidden = !key && !detail;
    // The box disappears when the problem is over, and the Hub does not know about a lost connection.
    if (isNew && shown) addPageLog("warn", shown);
  }
  function localize() {
    if (!embedded) {
      document.documentElement.lang = locale;
      document.title = locale === "ko"
        ? "FDAI 설치 마법사 · Lifecycle Hub"
        : "FDAI Setup Wizard · Lifecycle Hub";
    } else if (root instanceof HTMLElement) {
      root.lang = locale;
    }
    if ($("locale")) $("locale").value = locale;
    qsa("[data-i18n]").forEach(node => { node.textContent = text(node.dataset.i18n); });
    qsa("[data-i18n-aria-label]").forEach(node => {
      node.setAttribute("aria-label", text(node.dataset.i18nAriaLabel));
    });
    updateThemeToggleUi();
    if (lastPreflight) renderPreflightRows(lastPreflight);
    if (noticeKey) notice(noticeKey, noticeDetail);
    if (status) render();
    else renderTelemetryAndArch();
    if (typeof lastSupportLogPayload !== "undefined" && lastSupportLogPayload) renderSupportLogPreview();
  }
  function safeConsole(value) {
    if (typeof value !== "string") return null;
    try {
      const url = new URL(value);
      return url.protocol === "https:" && !url.username && !url.password ? url.href : null;
    } catch { return null; }
  }
  function reviewCurrent() {
    return connected && status?.phase === "review" && status.request_id && status.review &&
      Number.isFinite(Date.parse(status.review.expires_at)) && Date.parse(status.review.expires_at) > Date.now();
  }
  function controls() {
    const available = connected && !pending && !authenticating;
    const testing = networkTestRunning();
    const active = status?.phase === "working" || status?.phase === "review" || testing;
    const fresh = available && !active && (!status?.request_id || status?.phase === "ready");
    const recovery = !testing && ["failed", "blocked", "interrupted", "unverified"].includes(status?.phase);
    const hasAccounts = Array.isArray(status?.accounts) && status.accounts.length > 0;
    const activeAccount = hasAccounts ? status.accounts[0] : null;
    const activeIsMi = isManagedIdentityAccount(activeAccount);
    if (!userPickedAuthMode && hasAccounts && $("managed-identity")) {
      $("managed-identity").checked = activeIsMi;
    }
    const useMiSelected = Boolean($("managed-identity")?.checked);
    const authUserRadio = qs('input[name="auth-mode"][value="user"]');
    const authUamiRadio = qs('input[name="auth-mode"][value="uami"]');
    if (authUserRadio) authUserRadio.checked = !useMiSelected;
    if (authUamiRadio) authUamiRadio.checked = useMiSelected;
    if ($("card-auth-user")) $("card-auth-user").classList.toggle("is-selected", !useMiSelected);
    if ($("card-auth-uami")) $("card-auth-uami").classList.toggle("is-selected", useMiSelected);
    if ($("uami-guidance-box")) $("uami-guidance-box").hidden = !useMiSelected;
    const activeUserRaw = activeIsMi ? (activeAccount?.user || "") : (status?.entra_session?.principal || activeAccount?.user || "");
    if ($("account-section")) $("account-section").classList.toggle("is-connected", hasAccounts);
    if ($("account-connected-badge")) {
      $("account-connected-badge").hidden = !hasAccounts;
      $("account-connected-badge").textContent = text("accountConnectedBadge");
    }
    if ($("account-connected-banner")) {
      $("account-connected-banner").hidden = !hasAccounts;
      if (hasAccounts && $("account-connected-detail")) {
        const subName = activeAccount.name || activeAccount.id || "";
        const displayUser = formatAzureIdentityLabel(activeAccount, activeUserRaw);
        const miRoleSuffix = activeIsMi
          ? (locale === "ko" ? " · 머신 배포 신원" : " · Machine deploy identity")
          : "";
        $("account-connected-detail").textContent = displayUser
          ? `${displayUser} · ${subName}${miRoleSuffix}`
          : subName;
      }
    }
    const oneClick = useMiSelected ? [] : oneClickAccounts(status?.detected_accounts, activeAccount);
    if ($("account-help")) {
      $("account-help").textContent = text(autoConnect === "running" ? "autoConnecting" : hasAccounts ? "loginHelpConnected" : (oneClick.length > 0 ? "loginHelpOneClick" : "loginHelp"));
    }
    $("perm-switch-account").hidden = !hasAccounts || !fresh || activeStep !== 2;
    $("login").classList.toggle("secondary", hasAccounts || oneClick.length > 0);
    $("login").textContent = text(useMiSelected && !hasAccounts ? "loginUami" : (hasAccounts || oneClick.length > 0 ? "switchAccount" : "login"));
    $("login").disabled = !fresh && !(available && recovery);
    renderWorkstationAccounts(oneClick, $("login").disabled);
    syncOptionalFields();
    if (authUserRadio) authUserRadio.disabled = $("login").disabled;
    if (authUamiRadio) authUamiRadio.disabled = $("login").disabled;
    $("tenant").disabled = $("login").disabled || Boolean($("managed-identity")?.checked);
    if ($("device-code")) $("device-code").disabled = $("login").disabled;
    if ($("managed-identity")) $("managed-identity").disabled = $("login").disabled;
    if ($("managed-identity-id")) $("managed-identity-id").disabled = $("login").disabled || !Boolean($("managed-identity")?.checked);
    if ($("managed-identity-id-field")) $("managed-identity-id-field").hidden = !Boolean($("managed-identity")?.checked);
    $("accounts").disabled = !fresh;
    $("configuration-fields").disabled = !fresh || !hasAccounts || planning;
    if ($("install")) {
      const isHub = getSelectedInstallTarget() === "lifecycle-hub";
      const runtimeVal = isHub ? "container-apps" : (qs('input[name="runtime-platform"]:checked')?.value || "container-apps");
      const rgOk = isValidResourceGroup($("resource-group")?.value || "");
      const vnetOk = isValidVnetName($("vnet-name")?.value || "") && !vnetCidrErrorText($("vnet-cidr")?.value || "");
      const namingOk = isHub || isNamingValidNow();
      const privateNetOk = isPrivateNetworkValidNow(runtimeVal);
      $("install").dataset.i18n = planning ? "preparePlanning" : "prepare";
      setText("install", text($("install").dataset.i18n));
      $("install").disabled = planning || !fresh || !hasAccounts || !rgOk || !vnetOk || !namingOk || !privateNetOk ||
        (!isHub && Boolean(observeInputError(getObserveInputs())));
      // A private network is the default and needs an outbound path, so say why the button waits.
      const egressErr = fresh && hasAccounts ? egressInputError(getSelectedNetworkMode(), getEgressInputs()) : "";
      $("install-reason").hidden = $("install").hidden || !egressErr;
      setText("install-reason", egressErr ? text(egressErr) : "");
    }
    $("refresh").disabled = loading;
    const canLaunch = available && !launchPreparing && !testing && Boolean(reviewCurrent() || isDryRunSuccess(status));
    for (const id of ["dryrun-start", "deploy-open"]) $(id).disabled = !canLaunch;
    for (const id of ["approve", "deploy-test-first"]) $(id).disabled = !available || testing || !reviewCurrent();
    const canTestFailed = available && !testing && networkAfterFailure();
    $("network-test-run").disabled = !canLaunch && !canTestFailed;
    $("network-test-approve").disabled = !available || testing || !(reviewCurrent() || canTestFailed);
    $("network-test-stop").disabled = !available;
    $("decline").disabled = !available || testing || status?.phase !== "review";
    for (const id of ["replan", "expired-edit", "launch-edit", "network-test-edit", "prereq-edit"]) $(id).disabled = !available || testing;
    syncNetworkCheckUi();
    const orphan = orphanDeploymentState(status);
    $("resume").disabled = !available || active || status?.phase === "ready" || orphan.stillRunning;
    if ($("console-sign-in-apply")) $("console-sign-in-apply").disabled = !available || active || orphan.stillRunning;
    if ($("apply-recovery-continue")) $("apply-recovery-continue").disabled = !available || active || status?.phase === "ready" || orphan.stillRunning;
    $("inspect").disabled = !available || active;
    if ($("reset")) $("reset").disabled = !available || active || orphan.stillRunning;
    if ($("ready-new-install")) $("ready-new-install").disabled = !available || active || orphan.stillRunning;
    if ($("kill-orphan")) $("kill-orphan").disabled = !available || !orphan.canKill;
    if ($("kill-orphan-confirm-submit")) {
      $("kill-orphan-confirm-submit").disabled = !available || !orphan.canKill ||
        ($("kill-orphan-confirm-input")?.value.trim() || "") !== "STOP";
    }
    for (const id of ["abort-bootstrap", "abort-confirm-submit"]) $(id).disabled = !available || runKind() !== "running";
    $("recovery-edit").disabled = !available || active || orphan.stillRunning;
  }
  // "running" while the page checks the sign-in of this computer, "done" once it connected by itself.
  let autoConnect = "";
  let lastStopSummary = null;
  let activeStep = 1;
  let userNavStep = null;
  let pendingBackTarget = null;
  // Step 3 before an installation: which question is open, and which button waits for a new plan.
  let launchAsk = "", launchPreparing = "", launchWasExpired = false, launchWhitelist = null, launchPlan = null;
  let afterResetNotice = "";
  let lastRenderedPhase = "";
  function isDryRunSuccess(st) {
    if (!st || st.phase !== "unverified") return false;
    if (st.execution && st.execution.dry_run === true && st.execution.status === "succeeded") return true;
    return typeof st.message === "string" && st.message.startsWith("Dry-run plan verified");
  }
  const liveExecutionEnabled = () => status?.telemetry?.execute_live_enabled === true;
  function formatClock(iso) {
    const at = new Date(iso || "");
    return Number.isNaN(at.getTime()) ? "" : `${String(at.getHours()).padStart(2, "0")}:${String(at.getMinutes()).padStart(2, "0")}`;
  }
  // A lost connection is not an expiry, so this does not use `connected`. A running test renews the plan.
  function reviewExpired() {
    return status?.phase === "review" && Boolean(status.review) && !networkTestRunning() &&
      !(Date.parse(status.review.expires_at) > Date.now());
  }
  function renderPlanTime() {
    if (status?.phase !== "review" || !status.review) return;
    const expired = reviewExpired(), end = status.review.expires_at;
    setText("plan-time", networkTestRunning() ? "" : expired ? text("planExpiredAt")(formatClock(end)) : text("planTimeLeft")(Math.floor((Date.parse(end) - Date.now()) / 60000)));
    if (expired === launchWasExpired) return;
    renderLaunch();
    controls();
  }
  // Checks that an administrator or the operator must act on. A failed check without an administrator
  // command is a wrong value, and only the operator can correct it.
  function prerequisites(net) {
    const command = chk => typeof chk.action_commands === "string" && chk.action_commands.trim().length > 0;
    const open = (Array.isArray(lastPreflight?.checks) ? lastPreflight.checks : []).filter(chk =>
      chk && chk.status !== "pass" && chk.reference !== true && !(net.visible && String(chk.id).startsWith("network:")) &&
      (chk.status === "fail" || command(chk) || ["azure-rbac-delegation", "azure-resource-providers", "azure-readonly-policy-inspection"].includes(chk.id)));
    const mustFix = open.filter(chk => chk.status === "fail" && !command(chk));
    return { mustFix, items: [...mustFix, ...open.filter(chk => !mustFix.includes(chk))] };
  }
  function renderPrerequisites({ mustFix, items }) {
    const row = $("prereq-row"), fix = mustFix.length > 0;
    row.hidden = items.length === 0;
    row.dataset.state = fix ? "fail" : "note";
    setText("prereq-stat", text(fix ? "prereqFix" : "prereqReview")(fix ? mustFix.length : items.length));
    setText("prereq-help", [fix && text("prereqFixHelp"), items.length > mustFix.length && text("prereqReviewHelp")].filter(Boolean).join(" "));
    $("prereq-edit").hidden = !fix;
    const key = JSON.stringify([locale, items]);
    if ($("prereq-list").dataset.key === key) return;
    $("prereq-list").dataset.key = key;
    $("prereq-list").replaceChildren(...items.map(dryRunCheckRow));
    $("prereq-details").open = fix;
  }
  function renderDryRunRow({ net, expired, dryRunDone }) {
    $("dryrun-row").dataset.state = dryRunDone ? "done" : "";
    $("dryrun-tag").hidden = dryRunDone;
    const checks = (dryRunDone && status.dry_run?.checks) || [], open = checks.filter(chk => chk.status !== "pass").length;
    const results = $("dryrun-results"), resultsKey = JSON.stringify([locale, checks]);
    results.hidden = !checks.length;
    if (results.dataset.key !== resultsKey) {
      results.dataset.key = resultsKey;
      results.open = open > 0;
      setText("dryrun-results-summary", text("dryRunResults")(checks.length));
      $("dryrun-check-list").replaceChildren(...checks.map(dryRunCheckRow));
    }
    setText("dryrun-stat", dryRunDone ? (open ? text("dryRunNotes")(open) : text("dryRunClean")) : status.dry_run ? text("dryRunStale") : "");
    setText("dryrun-when", dryRunDone ? formatClock(status.dry_run?.finished_at || status.execution?.finished_at) : "");
    const notes = status.dry_run?.notes || status.execution?.notes;
    // A check that could not run is not a passed check, so say that the policies are unknown.
    const policyUnknown = dryRunDone && (Array.isArray(notes) ? notes : []).some(note => /^(arm_policy_validation|policy_inspection): not_measured/.test(String(note)));
    setText("dryrun-help", text(policyUnknown ? "dryRunPolicyUnknown" : "dryRunHelp"));
    $("dryrun-help").hidden = dryRunDone && !policyUnknown;
    $("dryrun-view-logs").hidden = !dryRunDone;
    setText("dryrun-start", text(launchPreparing === "dry-run" ? "dryRunLivePreparing" : dryRunDone ? "dryRunAgain" : "dryRunStart"));
    // Without live execution the dry run is the only thing to start here.
    $("dryrun-start").classList.toggle("secondary", liveExecutionEnabled() || dryRunDone || expired || net.running);
  }
  function renderDeployCard({ net, failed, fails, testFirst, expired, target }) {
    const live = liveExecutionEnabled(), asking = launchAsk === "deploy", ready = live && !testFirst && !fails && !expired && !net.running;
    $("deploy-card").dataset.ready = String(ready);
    $("dryrun-live-hint").hidden = live;
    $("deploy-desc").hidden = !live;
    setText("deploy-desc", text("deployDesc")(target.count, target.time));
    $("deploy-open").hidden = !live || asking;
    $("deploy-open").classList.toggle("secondary", !ready || launchAsk === "test");
    setText("deploy-open", text(launchPreparing === "deploy" ? "dryRunLivePreparing" : fails ? "deployAnyway" : "deployOpen"));
    const unproven = net.labelKey === "networkTestUnverified";
    const note = !live || asking ? "" : net.running ? "deployWaitTest" : expired ? "deployWaitPlan" : fails ? "deployLikelyFails"
      : !net.needsAck ? "" : unproven ? "deployUnproven" : "deployUntested";
    $("deploy-note").hidden = !note;
    $("deploy-note").dataset.kind = fails ? "bad" : net.running || expired ? "plain" : "warn";
    setText("deploy-note", note ? text(note) : "");
    $("decision-form").hidden = !asking;
    setText("deploy-ask-title", text(fails ? "deployAskFails" : !net.needsAck ? "deployAsk" : unproven ? "deployAskUnproven" : "deployAskUntested"));
    $("deploy-ask-risk").hidden = !fails && !net.needsAck;
    setText("deploy-ask-risk", text(fails ? "deployLikelyFails" : "deployAskUntestedRisk"));
    setText("deploy-ask-text", text("deployAskText")(target.rg, target.region, target.sub, target.count));
    // Only a Console that comes from a Release Hub reports itself.
    const planned = status.review?.target || {}, profile = status.guided_profile || {};
    const hub = planned.release_hub_url || profile.release_hub_url || "";
    $("installation-report-field").hidden = !hub.startsWith("https://") || (planned.install_target || profile.install_target) === "lifecycle-hub";
    setText("installation-report-note", text("installationReportNote")(hub.replace(/^https:\/\//, "")));
    $("deploy-test-first").hidden = !testFirst;
    setText("deploy-test-first", text(failed || unproven ? "networkTestAgain" : "deployTestFirst"));
    $("approve").classList.toggle("secondary", testFirst);
    setText("approve", text(fails ? "deployAnyway" : net.needsAck ? "approveUntested" : "approveLive"));
  }
  // The open plan and the result of its Dry Run are one screen, so nothing moves after a Dry Run.
  function renderTargetSummary(source, net) {
    const names = text("sumRange");
    // An existing VNet keeps its own range.
    const range = source.vnet_cidr || net.vnetCidr || existingPeering()?.cidr;
    const mode = source.network_access_mode || "public";
    setText("launch-place", `${$("review-target-rg").textContent} · ${$("review-target-region").textContent}`);
    setText("launch-network", mode === "public" ? names.public : [range || names.none, names[source.egress_mode]].filter(Boolean).join(" · "));
    setText("launch-version", $("review-target-edition").textContent);
    setText("launch-subscription", source.subscription_name || source.subscription_id || targetSubscription()?.name || "-");
    const rules = Array.isArray(launchWhitelist?.rules) ? launchWhitelist.rules.length : 0;
    $("review-whitelist-row").hidden = rules === 0;
    setText("review-whitelist-count", text("refRules")(rules));
  }
  // The button that continues an installation from its saved stage.
  function resumeName() {
    const { from } = runPosition();
    return from ? text("resumeFrom")(from) : text("resume");
  }
  // While the test found a problem or asks to start, its own button is the filled one instead of Resume.
  const networkTestFirst = () => networkAfterFailure() && (launchAsk === "test" || networkTestView(status.network_test).phase === "failed");
  // The test of a failed installation has its own card below the reason. It uses the plan of that run.
  function renderNetworkAfterFailure() {
    const shown = networkAfterFailure();
    $("run-network-card").hidden = !shown;
    place("network-test-card", shown ? "run-network-card" : "checks-network-slot");
    if (!shown) return false;
    const net = networkTestView(status.network_test), target = runTarget(), failed = net.phase === "failed";
    if (net.running || launchAsk !== "test") launchAsk = "";
    renderNetworkTest({
      net, blockers: [], failed, testFirst: failed, expired: false, resume: resumeName(),
      target: { rg: target.resource_group || "-", sub: target.subscription_name || target.subscription_id || targetSubscription()?.name || "-" },
    });
    $("resume").classList.toggle("secondary", networkTestFirst());
    return true;
  }
  function renderLaunch() {
    const review = status?.phase === "review" ? status.review : null;
    const afterFailure = renderNetworkAfterFailure();
    const afterDryRun = isDryRunSuccess(status);
    $("review-section").hidden = !review && !afterDryRun;
    launchWasExpired = reviewExpired();
    if (!review && !afterDryRun) { if (!afterFailure) launchAsk = ""; return; }
    const profile = status.guided_profile || {}, source = review?.target || profile;
    const net = networkTestView(status.network_test);
    if (!review || launchWasExpired || net.running) launchAsk = "";
    const blockers = net.visible && net.canRun && !net.running && !net.passed ? networkPreflightRows().filter(chk => chk.status === "fail") : [];
    const failed = net.visible && (net.phase === "failed" || blockers.length > 0);
    const needs = prerequisites(net);
    const count = (review?.planned_resources || profile.planned_resources || []).length;
    const time = formatTotalEstimate(source).value;
    const state = {
      net, blockers, failed, expired: launchWasExpired, fails: failed || needs.mustFix.length > 0,
      testFirst: net.needsAck && net.canRun && !net.running && blockers.length === 0,
      dryRunDone: status.dry_run ? status.dry_run.matches_plan === true : afterDryRun,
      target: {
        rg: $("review-target-rg").textContent, region: $("review-target-region").textContent,
        sub: source.subscription_name || source.subscription_id || targetSubscription()?.name || "-", count, time: time === "-" ? "" : time,
      },
    };
    setText("review-heading", text(launchWasExpired ? "planExpired" : "planReady"));
    if (!review) setText("plan-time", "");
    $("decline").hidden = !review || launchWasExpired;
    $("launch-edit").hidden = Boolean(review);
    $("expired").hidden = !launchWasExpired;
    setText("expired-keep", text(net.passed || net.checks.length ? "planExpiredKeepTest" : "planExpiredKeep"));
    setText("replan", text(launchPreparing === "replan" ? "dryRunLivePreparing" : "replan"));
    renderTargetSummary(source, net);
    renderInstallDocument();
    setText("checks-note", launchWasExpired || net.running || state.fails || !liveExecutionEnabled() || state.dryRunDone ? "" : text(net.passed || !net.visible ? "checksSkipDry" : "checksSkipAll"));
    renderPrerequisites(needs);
    renderNetworkTest(state);
    renderDryRunRow(state);
    renderDeployCard(state);
    renderPlanTime();
  }
  // Starts a test, a Dry Run or a deployment. A finished Dry Run used up its plan, so the same values
  // are planned again first. The two actions that create resources ask in place before they start.
  async function launch(kind) {
    if (!connected || pending || launchPreparing) return;
    if (kind !== "test" || !networkAfterFailure()) {
      if (!status.review && !(await replan(kind))) return;
      if (!reviewCurrent()) return;
    }
    if (kind === "dry-run") return decide(true);
    launchAsk = kind;
    renderLaunch();
    controls();
    $(kind === "test" ? "network-test-confirm-text" : "deploy-ask-title").focus({ preventScroll: true });
    $(kind === "test" ? "network-test-ask" : "decision-form").scrollIntoView({ behavior: "smooth", block: "nearest" });
  }
  function closeLaunchAsk(focusId) {
    launchAsk = "";
    $("installation-serial").value = "";
    renderLaunch();
    controls();
    $(focusId).focus();
  }
  // The server keeps the values of the plan, so an empty request plans the same thing again.
  async function replan(kind) {
    const old = status.review?.id;
    launchPreparing = kind;
    renderLaunch();
    try {
      await action("install", old ? { replaces_review_id: old } : {});
      // A status poll that started before the request can still show the page without the new plan.
      if (!status.review || status.review.id === old) await loadStatus(false);
    } finally {
      launchPreparing = "";
      renderLaunch();
      controls();
    }
    return Boolean(reviewCurrent());
  }
  function resolveNaturalStep(phase, hasAccounts) {
    const ready = connected && phase === "ready" && status?.deployment_ready === true;
    const inReviewOrApply = ["review", "blocked", "failed", "interrupted", "unverified"].includes(phase) ||
      (phase === "working" && ["install", "resume", "bind_hub_entra"].includes(status?.action));
    if (ready) return 4;
    if (inReviewOrApply) return 3;
    if (hasAccounts) return 2;
    return 1;
  }
  function isStepReachable(stepNum, phase, hasAccounts) {
    const working = phase === "working";
    const ready = connected && phase === "ready" && status?.deployment_ready === true;
    const hasReviewOrRun = ["review", "blocked", "failed", "interrupted", "unverified"].includes(phase) ||
      (phase === "working" && ["install", "resume", "bind_hub_entra"].includes(status?.action)) || ready;
    if (working) return stepNum === 1 || stepNum === 2 || stepNum === 3;
    if (stepNum === 1) return true;
    if (stepNum === 2) return hasAccounts || hasReviewOrRun;
    if (stepNum === 3) return hasReviewOrRun;
    if (stepNum === 4) return ready;
    return false;
  }
  function hasRetainedCheckpoint() {
    return ["failed", "blocked", "interrupted"].includes(status?.phase) &&
      Boolean(status?.telemetry?.resume_checkpoint?.can_resume_in_place);
  }
  function confirmDestructiveReset() {
    if (!hasRetainedCheckpoint()) return true;
    if (typeof window.confirm !== "function") return true;
    const ckpt = status?.telemetry?.resume_checkpoint;
    const doneN = Number(ckpt?.completed_count || 0);
    const totalN = Number(ckpt?.total_stages || 0);
    const msg = locale === "ko"
      ? `저장된 중단 체크포인트(${doneN}/${totalN}단계 완료)가 삭제되고 처음부터 다시 설정하게 됩니다. 계속해서 설정을 초기화할까요?`
      : `This will discard the retained resume checkpoint (${doneN}/${totalN} stages completed) and reset your deployment configuration. Continue?`;
    return window.confirm(msg);
  }
  function capturePreservedAllowedCidrs() {
    const currentVal = ($("console-allowed-cidrs")?.value || status?.guided_profile?.console_allowed_cidrs || "").trim();
    if (currentVal) preservedConsoleAllowedCidrs = currentVal;
  }
  function navigateToStep(targetStep) {
    if (!status) return false;
    const phase = status.phase || "idle";
    const hasAccounts = Array.isArray(status.accounts) && status.accounts.length > 0;
    if (!isStepReachable(targetStep, phase, hasAccounts)) return false;
    if (phase === "review" && targetStep < 3) {
      if (status.network_test?.job?.status === "running") return false;
      pendingBackTarget = targetStep;
      decide(false);
      return true;
    }
    if (["unverified", "blocked", "failed", "interrupted"].includes(phase) && targetStep === 2 && status.request_id) {
      if (networkTestRunning()) return false;
      if (!confirmDestructiveReset()) return false;
      capturePreservedAllowedCidrs();
      pendingBackTarget = 2;
      action("reset");
      return true;
    }
    const layout = $("wizard-layout");
    if (layout) layout.dataset.stepDir = targetStep >= activeStep ? "forward" : "backward";
    userNavStep = targetStep;
    activeStep = targetStep;
    updateStepper(phase);
    renderRun(runKind());
    placeLiveConsole();
    controls();
    return true;
  }
  function renderReviewTargetBlueprint(review) {
    const profile = status?.guided_profile || {};
    const target = review?.target || profile;
    const subscription = targetSubscription();
    const runtimeVal = target.runtime_platform || profile.runtime_platform || "container-apps";
    const dbVal = target.database_placement || profile.database_placement || (runtimeVal === "container-apps" ? "postgres-aca" : "postgres-flex");
    const regionVal = target.region || profile.region || "koreacentral";
    const editionVal = target.edition || profile.edition || "lite-observe-alert";
    const effRg = getEffectiveResourceGroup(runtimeVal, regionVal);
    const rgName = target.resource_group || profile.resource_group || effRg.value;
    const rgMode = target.resource_group_mode || profile.resource_group_mode || effRg.mode;
    const subId = target.subscription_id || subscription?.id || "";
    const subName = target.subscription_name || (subId === subscription?.id ? subscription.name : "");
    const subText = subId ? formatSubscription({ id: subId, name: subName }) : (subName || text("notConnected"));
    setText("review-target-sub", subText);
    const policyOverrides = Array.isArray(review?.policy_argv_overrides)
      ? review.policy_argv_overrides.filter(o => typeof o === "string" && o.trim())
      : [];
    if ($("review-policy-overrides-row")) {
      $("review-policy-overrides-row").hidden = policyOverrides.length === 0;
      setText("review-policy-overrides", policyOverrides.join(" "));
    }
    $("review-tenant-row").hidden = !target.tenant_id;
    setText("review-target-tenant", target.tenant_id || "-");
    setText("review-target-rg", rgName);
    const rgBadge = $("review-target-rg-badge");
    if (rgBadge) {
      const enteredRg = rgMode === "custom" && profile.resource_group_generated !== true;
      rgBadge.dataset.mode = enteredRg ? "custom" : "auto";
      setText("review-target-rg-badge", text(enteredRg ? "rgModeCustom" : "rgModeAuto"));
    }
    const reviewTagsStr = formatTagsMap(target.resource_tags ?? profile.resource_tags);
    if ($("review-tags-row")) {
      $("review-tags-row").hidden = !reviewTagsStr;
      if (reviewTagsStr) setText("review-target-tags", reviewTagsStr);
    }
    setText("review-target-vnet", formatVnetSummary(target.vnet_name ?? profile.effective_vnet_name ?? profile.vnet_name, (target.vnet_cidr ?? profile.vnet_cidr) || networkTestView(status?.network_test).vnetCidr));
    const reviewNetMode = target.network_access_mode ?? profile.network_access_mode ?? "public";
    const reviewCidrs = (target.console_allowed_cidrs ?? profile.console_allowed_cidrs ?? "").trim();
    const reviewNetSummary = reviewNetMode === "private-backends" && reviewCidrs
      ? `${formatNetworkModeLabel(reviewNetMode)} · ${locale === "ko" ? "IP 허용" : "IP allowlist"}: ${reviewCidrs}`
      : formatNetworkModeLabel(reviewNetMode);
    const reviewEgress = { udr: `${text("egressUdr")} (${target.egress_next_hop_ip || "-"})`, nat: text("egressNat"), existing: text("egressExisting") }[target.egress_mode];
    const reviewPeerings = [target.fdai_peering_name, target.hub_peering_name].filter(Boolean).join(", ");
    setText("review-target-network", reviewNetMode !== "public" && reviewEgress
      ? `${reviewNetSummary} · ${reviewEgress}${reviewPeerings ? ` · ${text("reviewPeeringNames")}: ${reviewPeerings}` : ""}` : reviewNetSummary);
    setText("review-target-region", regionVal);
    setText("review-target-runtime", `${formatRuntimeShort(runtimeVal)} · ${formatDbShort(dbVal, locale)}`);
    const revVer = target.release_version || profile.release_version || getSelectedReleaseInfo().version || "";
    const revCh = target.release_channel || profile.release_channel || getSelectedReleaseInfo().channel || "";
    const verSummary = revVer ? `v${revVer}${revCh ? ` [${revCh}]` : ""}` : text("signedImages");
    if ($("review-observe-row")) {
      $("review-observe-row").hidden = !target.observe_scope;
      setText("review-target-observe", target.observe_scope ? formatObserveScope(target) : "-");
    }
    if ($("review-ai-row")) {
      $("review-ai-row").hidden = !target.ai_model || target.install_target === "lifecycle-hub";
      setText("review-target-ai", text(target.ai_model === "existing" ? "aiModelExisting" : "aiModelAuto"));
    }
    const estimate = formatTotalEstimate(target);
    setText("review-target-time", estimate.value);
    setText("review-target-time-note", estimate.note);
    const consoleTarget = (target.install_target || profile.install_target) !== "lifecycle-hub";
    const hubImage = String(target.hub_image || "").split("/").pop().replace(/(@sha256:[0-9a-f]{12})[0-9a-f]+$/, "$1");
    setText("review-target-edition", consoleTarget ? `${formatEditionShort(editionVal, locale)} · ${verSummary}` : hubImage || text("hubImageNewest"));
    const planned = [review?.planned_resources, profile.planned_resources].find(Array.isArray) || [];
    const resourceItems = !consoleTarget ? planned.map(r => (locale === "ko" && r.label_ko) || r.label || r.key) : runtimeVal === "container-apps"
      ? (dbVal === "postgres-flex"
        ? (locale === "ko" ? ["리소스 그룹", "ACA 환경", "Console/Operator/Core 앱", "ACR", "관리 ID", "PostgreSQL Flexible Server"] : ["Resource group", "ACA Environment", "Console/Operator/Core apps", "ACR", "Managed identities", "PostgreSQL Flexible Server"])
        : (locale === "ko" ? ["리소스 그룹", "ACA 환경", "Console/Operator/Core/PG 내부 앱", "ACR", "관리 ID", "Log Analytics"] : ["Resource group", "ACA Environment", "Console/Operator/Core/PG internal app", "ACR", "Managed identities", "Log Analytics"]))
      : (dbVal === "postgres-flex"
        ? (locale === "ko" ? ["리소스 그룹", "AKS 클러스터", "ACR", "관리 ID", "PostgreSQL Flexible Server", "워크로드 배포"] : ["Resource group", "AKS Cluster", "ACR", "Managed identities", "PostgreSQL Flexible Server", "Workloads"])
        : (locale === "ko" ? ["리소스 그룹", "AKS 클러스터", "ACR", "관리 ID", "PostgreSQL StatefulSet(PVC)", "워크로드 배포"] : ["Resource group", "AKS Cluster", "ACR", "Managed identities", "PostgreSQL StatefulSet (PVC)", "Workloads"]));
    if (consoleTarget) resourceItems.push("Key Vault");
    if (consoleTarget && reviewNetMode !== "public") {
      const egressMode = target.egress_mode || profile.egress_mode;
      resourceItems.push("VNet", locale === "ko" ? "프라이빗 엔드포인트" : "Private Endpoints");
      if (egressMode === "udr") resourceItems.push(locale === "ko" ? "경로 테이블(UDR)" : "Route table (UDR)");
      if (egressMode === "nat") resourceItems.push(locale === "ko" ? "NAT 게이트웨이" : "NAT gateway");
    }
    const resEl = $("review-target-resources");
    if (resEl) { resEl.replaceChildren(...resourceItems.map(item => { const chip = document.createElement("span"); chip.className = "resource-chip"; chip.textContent = item; return chip; })); }
    const mismatchEl = $("review-version-mismatch");
    if (mismatchEl && (target.install_target || profile.install_target) === "lifecycle-hub") {
      mismatchEl.hidden = true;
    } else if (mismatchEl) {
      const uiCfg = readNamingConfigFromUi();
      const uiHasCustomNaming = hasCustomPatternInputs(uiCfg) || Object.keys(uiCfg.overrides).length > 0;
      const backendHasNaming = Boolean(
        Object.prototype.hasOwnProperty.call(profile, "naming") ||
        Object.prototype.hasOwnProperty.call(review || {}, "naming")
      );
      const clientRgRow = computeClientPlannedResources(runtimeVal, dbVal, regionVal).find(r => r.key === "resource_group");
      const rgDiffersFromCustom = uiHasCustomNaming && clientRgRow && rgName && clientRgRow.name !== rgName;
      if ((uiHasCustomNaming && (!backendHasNaming || planned.length === 0)) || rgDiffersFromCustom) {
        mismatchEl.hidden = false;
        mismatchEl.textContent = locale === "ko"
          ? `주의: 실행 중인 fdai-hub 백엔드가 구버전이거나 커스텀 명명 규칙(${clientRgRow?.name || "사용자 지정"})을 반영하지 않았습니다(계획 RG: ${rgName}). 최신 fdai-hub 바이너리로 업데이트·재시작한 뒤 계획을 다시 생성하세요.`
          : `Warning: The running fdai-hub backend did not apply your custom naming policy (${clientRgRow?.name || "custom"}; planned RG: ${rgName}). Update and restart the fdai-hub binary to match this UI before deploying.`;
      } else {
        mismatchEl.hidden = true;
        mismatchEl.textContent = "";
      }
    }
    const plannedCard = $("review-planned-card");
    const plannedBody = $("review-planned-body");
    if (plannedCard && plannedBody) {
      plannedCard.hidden = planned.length === 0;
      if ($("review-planned-count")) {
        setText("review-planned-count", text("refNames")(planned.length));
      }
      plannedBody.replaceChildren(...planned.map(r => {
        const tr = document.createElement("tr");
        const tdLbl = document.createElement("td");
        tdLbl.textContent = locale === "ko" ? (r.label_ko || r.label || r.key) : (r.label || r.key);
        const tdName = document.createElement("td");
        tdName.className = "mono-id";
        tdName.textContent = r.name || "-";
        const tdSrc = document.createElement("td");
        tdSrc.textContent = r.source === "override" ? (locale === "ko" ? "수동 지정" : "Override")
          : r.source === "pattern" ? (locale === "ko" ? "커스텀 규칙" : "Pattern")
          : "CAF";
        tr.append(tdLbl, tdName, tdSrc);
        return tr;
      }));
      const revFixed = $("review-fixed-note");
      const fixedList = Array.isArray(review?.fixed_resources) ? review.fixed_resources : [];
      if (revFixed) {
        if (fixedList.length > 0) {
          const items = fixedList.map(f => `${f.name} — ${(locale === "ko" && f.reason_ko) ? f.reason_ko : (f.reason || "")}`);
          revFixed.textContent = (locale === "ko" ? "고정 Azure 예약 리소스: " : "Fixed Azure-reserved resource: ") + items.join(" / ");
          revFixed.hidden = false;
        } else {
          revFixed.hidden = true;
        }
      }
    }
    launchPlan = withTestedVnetRange(review?.network_whitelist || profile?.network_whitelist || null, networkTestView(status?.network_test).vnetCidr);
    launchWhitelist = withChosenFeatures(launchPlan);
    renderNetworkWhitelistCard("review-whitelist-card", launchPlan);
  }
  function updateNavBar(phase, hasAccounts, ready) {
    const prevBtn = $("wizard-prev-btn");
    const prevLbl = $("wizard-prev-label");
    const nextBtn = $("wizard-next-btn");
    const nextLbl = $("wizard-next-label");
    const installBtn = $("install");
    const indicator = $("wizard-step-indicator");
    const working = phase === "working";
    if (indicator) {
      indicator.textContent = locale === "ko" ? `${activeStep} / 4단계` : `Step ${activeStep} of 4`;
    }
    if (prevBtn) {
      if (activeStep <= 1) {
        prevBtn.hidden = true;
      } else {
        prevBtn.hidden = false;
        const key = working && activeStep === 3
          ? "navInspectConfig"
          : (activeStep === 2 ? "navPrevConnect" : activeStep === 3 ? "navPrevEditTarget" : "navPrevInspect");
        if (prevLbl) {
          prevLbl.dataset.i18n = key;
          prevLbl.textContent = text(key);
        }
        prevBtn.disabled = !connected || pending;
        prevBtn.title = "";
      }
    }
    if (nextBtn) {
      if (working && activeStep < 3) {
        nextBtn.hidden = false;
        if (nextLbl) {
          nextLbl.dataset.i18n = "navReturnProgress";
          nextLbl.textContent = text("navReturnProgress");
        }
        nextBtn.disabled = !connected || pending;
      } else if (activeStep === 1) {
        nextBtn.hidden = false;
        if (nextLbl) {
          nextLbl.dataset.i18n = "navNextTarget";
          nextLbl.textContent = text("navNextTarget");
        }
        nextBtn.disabled = !connected || pending || !hasAccounts;
      } else if (activeStep === 3 && ready) {
        nextBtn.hidden = false;
        if (nextLbl) {
          nextLbl.dataset.i18n = "navNextReady";
          nextLbl.textContent = text("navNextReady");
        }
        nextBtn.disabled = !connected || pending;
      } else {
        nextBtn.hidden = true;
      }
    }
    if ($("working-readonly-banner")) {
      $("working-readonly-banner").hidden = !(working && activeStep !== 3);
    }
    if (installBtn) {
      installBtn.hidden = activeStep !== 2 || working;
    }
  }
  function updateStepper(phase) {
    const hasAccounts = Array.isArray(status?.accounts) && status.accounts.length > 0;
    const ready = connected && phase === "ready" && status?.deployment_ready === true;
    const naturalStep = resolveNaturalStep(phase, hasAccounts);
    if (phase !== lastRenderedPhase) {
      const prevStep = activeStep;
      if (pendingBackTarget !== null && phase === "idle") {
        userNavStep = pendingBackTarget;
        activeStep = pendingBackTarget;
        pendingBackTarget = null;
      } else {
        pendingBackTarget = null;
        userNavStep = null;
        activeStep = naturalStep;
      }
      const layout = $("wizard-layout");
      if (layout) layout.dataset.stepDir = activeStep >= prevStep ? "forward" : "backward";
      lastRenderedPhase = phase;
    } else if (userNavStep !== null && isStepReachable(userNavStep, phase, hasAccounts)) {
      activeStep = userNavStep;
    } else {
      activeStep = naturalStep;
    }
    const layout = $("wizard-layout");
    if (layout) {
      layout.dataset.activeStep = String(activeStep);
      layout.dataset.phase = phase || "idle";
      layout.dataset.dryRun = String(isDryRunSuccess(status));
    }
    const workspace = $("wizard-workspace");
    if (workspace) workspace.dataset.stepView = String(activeStep);
    for (let s = 1; s <= 4; s += 1) {
      const panel = $(`step-panel-${s}`);
      if (panel) panel.hidden = s !== activeStep;
      const node = $(`step-${s}`);
      if (node) {
        const st = s === activeStep
          ? "active"
          : (s < activeStep || (s === 1 && hasAccounts) || (s === 2 && naturalStep >= 3) || (s === 3 && ready))
            ? "done"
            : "pending";
        node.dataset.state = st;
        if (st === "active") node.setAttribute("aria-current", "step");
        else node.removeAttribute("aria-current");
        const trigger = node.querySelector(".step-trigger");
        if (trigger) {
          const clickable = s !== activeStep && isStepReachable(s, phase, hasAccounts) && !pending;
          trigger.dataset.clickable = String(clickable);
          trigger.disabled = !clickable && s !== activeStep;
        }
      }
    }
    scheduleObserveOptions();
    const accountSec = $("account-section");
    if (accountSec) accountSec.dataset.connected = String(hasAccounts);
    updateNavBar(phase, hasAccounts, ready);
  }
  function renderBindExecution() {
    const box = $("bind-exec-box");
    if (!box) return;
    const view = bindExecutionView(status?.bind_execution, locale);
    box.hidden = !view;
    if (!view) return;
    const badge = $("bind-exec-badge");
    if (badge) {
      badge.dataset.phase = view.phase;
      setText("bind-exec-badge", view.label);
    }
    setText("bind-exec-meta", view.meta);
    const detail = $("bind-exec-detail");
    if (detail) {
      const diag = status?.last_failure_diagnosis;
      const bindDiag = diag && typeof diag === "object" && diag.job_kind === "bind_hub_entra" ? diag : null;
      const lines = [];
      if (view.status === "failed") {
        lines.push(bootstrapErrorMessage("hub_entra_bind_failed", locale));
        if (bindDiag) {
          const hint = failureCategoryHint(bindDiag.category, locale);
          if (hint) lines.push(hint);
          const rem = (locale === "ko" && bindDiag.remediation_ko) ? bindDiag.remediation_ko : bindDiag.remediation;
          if (rem) lines.push(`${bindDiag.category ? `[${bindDiag.category}] ` : ""}${rem}`);
        }
      }
      detail.hidden = lines.length === 0;
      setText("bind-exec-detail", lines.join(" "));
    }
  }
  function renderOrphanAndStopSummary(recoveryVisible) {
    const orphan = orphanDeploymentState(status);
    const banner = $("orphan-running-banner");
    if (banner) {
      banner.hidden = !orphan.stillRunning;
      const detail = $("orphan-running-detail");
      if (detail) {
        const key = orphan.locked ? "orphanLockedHelp" : "orphanRunningHelp";
        detail.dataset.i18n = key;
        detail.textContent = text(key);
      }
      if ($("kill-orphan")) $("kill-orphan").hidden = !orphan.canKill;
      if (!orphan.canKill && $("kill-orphan-confirm-panel")) $("kill-orphan-confirm-panel").hidden = true;
    }
    if (lastStopSummary && ["working", "ready", "idle", "review"].includes(status?.phase)) lastStopSummary = null;
    const view = recoveryVisible ? describeStopSummary(lastStopSummary, locale) : null;
    $("stop-summary-box").hidden = !view;
    if (!view) return;
    setText("stop-summary-stage", view.stage
      ? `${text("stopSummaryStage")}: ${view.stage}${view.resourceGroup ? ` · RG ${view.resourceGroup}` : ""}`
      : text("stopSummaryNoStage"));
    $("stop-summary-resources").hidden = view.resources.length === 0;
    $("stop-summary-resources").replaceChildren(...view.resources.map(r => {
      const li = document.createElement("li");
      li.textContent = r;
      return li;
    }));
    setText("stop-summary-guidance", view.guidance);
  }
  let handoffTried = false, lastRunKind = null;
  function closeAbortPanel() {
    $("abort-confirm-panel").hidden = true;
    $("abort-bootstrap").hidden = false;
  }
  const isHandoffDiagnosis = diag => Boolean(diag && typeof diag === "object" && (diag.is_handoff === true ||
    ["rbac_role_assignment_denied", "entra_app_permission_denied", "azure_provider_registration_denied", "azure_rg_creation_denied"].includes(diag.category)));
  // What the screen shows after an installation started. "" means that there is no installation to show.
  function runKind() {
    const phase = status?.phase, exec = status?.execution;
    if (isDryRunSuccess(status)) return "";
    if (phase === "working") return exec && status.action !== "bind_hub_entra" && (exec.status === "running" || ["install", "resume"].includes(status.action)) ? "running" : "";
    if (phase === "ready") return status.deployment_ready === true ? "done" : "";
    if (!["failed", "blocked", "interrupted", "unverified"].includes(phase)) return "";
    if (exec?.status === "still_running") return "orphan";
    if (["blocked", "failed"].includes(phase) && isHandoffDiagnosis(status.last_failure_diagnosis)) return "handoff";
    const byOperator = ["operator_aborted", "operator_cancelled", "orphan_process_terminated"];
    return byOperator.includes(status.error_code) || byOperator.includes(exec?.error_code) ? "stopped" : "failed";
  }
  // `at` is the stage that runs or stopped, `from` is the stage that a resume starts with. 0 means unknown.
  function runPosition() {
    const prog = resolveStageProgress(), saved = status?.telemetry?.resume_checkpoint;
    const ckpt = saved?.can_resume_in_place ? saved : null;
    const from = prog.catalog.findIndex(stage => stage.id === ckpt?.resume_from_stage) + 1;
    const started = prog.currentIdx >= 0;
    return { ckpt, from, total: prog.catalog.length, at: started ? prog.currentIdx + 1 : from, done: started ? prog.completedCount : Number(ckpt?.completed_count || 0) };
  }
  // An installation keeps its own target, also after the form changed.
  function runTarget() {
    const exec = status?.execution || {}, profile = status?.guided_profile || {}, decision = status?.last_decision || {};
    const own = {};
    for (const key of ["resource_group", "region", "runtime_platform", "database_placement"]) {
      const value = exec[key] || (status?.phase === "ready" ? decision[key] : "");
      if (value) own[key] = value;
    }
    return { ...profile, ...own };
  }
  function runFacts() {
    const exec = status?.execution, tel = status?.telemetry;
    const finished = exec?.finished_at || "";
    return { at: formatClock(finished), took: spoken(finished ? formatElapsedBetween(exec.started_at, finished) : tel?.total_duration || "") };
  }
  function renderRun(kind) {
    const exec = status?.execution || null, dry = exec?.dry_run === true, unverified = status?.phase === "unverified";
    const { at, done, total, from } = runPosition(), facts = runFacts(), heads = text("runHead");
    const onStep4 = kind === "done" && activeStep === 4;
    const layout = $("wizard-layout");
    layout.dataset.run = kind;
    layout.dataset.statusHidden = String(Boolean(kind) && !status?.bind_execution);
    const home = !kind ? "review" : onStep4 ? "ready" : "run";
    place("launch-summary", `${home}-summary-slot`);
    place("launch-refs", `${home}-refs-slot`);
    place("run-board", onStep4 ? "ready-board-slot" : "run-board-slot");
    $("launch-summary").hidden = ["failed", "handoff", "orphan"].includes(kind);
    $("advanced-diag-details").hidden = Boolean(kind);
    $("run-head").hidden = !kind;
    const failed = unverified ? heads.unverified : at ? heads[dry ? "failedDry" : "failed"](at) : heads.failedPlain;
    setText("run-heading", { running: heads[dry ? "workingDry" : "working"], stopped: heads[dry ? "stoppedDry" : "stopped"], failed }[kind] || heads[kind] || "");
    if (kind && lastRunKind !== null && kind !== lastRunKind) {
      const top = $(onStep4 ? "ready-heading" : "run-head").getBoundingClientRect().top;
      if (top < 0 || top > window.innerHeight * 0.6) $(onStep4 ? "ready-heading" : "run-head").scrollIntoView({ behavior: "smooth", block: "center" });
    }
    lastRunKind = kind;
    setText("run-meta", kind === "running" ? text(dry ? "runKeepsDry" : "runKeeps") : kind === "done" ? text("readyFinished")(facts.at, facts.took)
      : [at > 0 && text("runDone")(done, total), kind !== "orphan" && facts.took, dry && text("runNoChange")].filter(Boolean).join(" · "));
    $("run-now").hidden = kind !== "running";
    if (kind !== "running") closeAbortPanel();
    setText("abort-bootstrap", text(dry ? "runStopDry" : "runStop"));
    setText("abort-ask-title", text(dry ? "runStopAskDry" : "runStopAsk"));
    setText("abort-ask-text", dry ? text("runStopTextDry") : text("runStopText")(at));
    setText("abort-confirm-submit", text(dry ? "runStopDry" : "runStop"));
    setText("abort-confirm-cancel", text(dry ? "runKeepDry" : "runKeep"));
    $("ready-record").hidden = !onStep4;
    setText("ready-record-note", text("readyRecordNote")(done));
    setText("ready-meta", text("readyFinished")(facts.at, facts.took));
    $("review-planned-help").hidden = Boolean(kind);
    setText("review-planned-heading", text(kind === "done" ? "refCreated" : "reviewPlannedHeading"));
  }
  // One card says why the installation stopped and how to continue. Everything else is below it.
  function renderStopCard(kind, adjustable) {
    const card = $("failure-diagnosis-card"), exec = status?.execution || null, dry = exec?.dry_run === true;
    const diag = ["failed", "handoff"].includes(kind) && status.last_failure_diagnosis?.category ? status.last_failure_diagnosis : null;
    const { ckpt, from, done, at, total } = runPosition();
    card.hidden = !["failed", "handoff", "stopped"].includes(kind);
    if (kind !== "handoff") handoffTried = false;
    if (card.hidden) return;
    card.dataset.kind = kind === "handoff" || (kind === "failed" && dry) ? "note" : kind === "stopped" ? "ok" : "fail";
    const command = kind === "handoff" && typeof diag.handoff_commands === "string" ? diag.handoff_commands.trim() : "";
    const verified = status.handoff_verification;
    const resume = kind === "stopped" ? text(dry ? "resumeDry" : "resumeStopped") : command ? text("resumeUnchecked")
      : dry ? text("resumeDry") : resumeName();
    setText("resume", resume);
    $("resume").hidden = adjustable || Boolean(command && !handoffTried && !verified);
    $("resume").classList.toggle("secondary", Boolean(command) || networkTestFirst());
    $("verify-handoff-btn").hidden = !command;
    $("verify-handoff-btn").disabled = pending;
    setText("verify-handoff-btn", text(pending && pendingAction === "verify_handoff" ? "verifyingHandoff" : "verifyHandoff"));
    $("recovery-edit").hidden = kind !== "failed";
    // The guidance of the Hub names the button that continues.
    const localized = key => (locale === "ko" && diag?.[`${key}_ko`]) || diag?.[key] || "";
    const guidance = withButtonName(localized("remediation"), command ? text("verifyHandoff") : adjustable ? $("apply-recovery-continue").textContent : resume, locale);
    const title = kind === "stopped" ? (dry ? text("stoppedTitleDry") : text("stoppedTitle")(from))
      : failureTitle(diag?.category || exec?.error_code || status.error_code, locale) || text(status.phase === "unverified" ? "failUnverified" : "failPlain");
    setText("failure-diag-heading", title);
    const wait = describeStopSummary(lastStopSummary, locale)?.waitSecs;
    const words = kind === "stopped" ? [text(dry ? "runStopTextDry" : "stoppedCost"), !dry && wait && text("stoppedWait")(wait)]
      : command ? [text("handoffWaits")(at), done > 0 && text("handoffKeeps")(done)]
      : diag ? [guidance.startsWith(`${title}. `) ? guidance.slice(title.length + 2) : guidance]
      // After a restart the message already says what to do.
      : [localizeMessage(status.message), status.error_code !== "hub_restarted_during_execution" && bootstrapErrorMessage(status.error_code, locale)];
    setText("failure-diag-text", words.filter(Boolean).join(" "));
    const findings = kind === "failed" && Array.isArray(status.plan_findings) ? status.plan_findings : [];
    $("failure-plan-list").hidden = !findings.length;
    $("failure-plan-list").replaceChildren(...findings.map(dryRunCheckRow));
    const hint = failureCategoryHint(diag?.category, locale);
    $("failure-diag-category-hint").hidden = !hint;
    setText("failure-diag-category-hint", hint || "");
    const upgraded = ckpt?.hub_upgraded_since_checkpoint && ckpt.saved_hub_build_sha && ckpt.current_hub_build_sha;
    const restored = upgraded ? text("runUpgraded")(ckpt.saved_hub_build_sha, ckpt.current_hub_build_sha) : ckpt?.persisted_across_restart && text("runRestored");
    const detail = [!command && !dry && ckpt && done > 0 && done < total && text("runSkips")(done), restored].filter(Boolean).join(" ");
    $("resume-checkpoint-detail").hidden = !detail;
    setText("resume-checkpoint-detail", detail);
    $("failure-wrong-role-note").hidden = !localized("handoff_wrong_role_note");
    setText("failure-wrong-role-note", localized("handoff_wrong_role_note"));
    $("failure-handoff-box").hidden = !command;
    setText("failure-handoff-code", command);
    setText("failure-handoff-role-title", localized("handoff_role") ? text("handoffRole")(localized("handoff_role")) : "");
    $("failure-entra-recovery-box").hidden = diag?.category !== "entra_app_permission_denied";
    if (document.activeElement !== $("recovery-entra-app-id")) $("recovery-entra-app-id").value = ($("console-entra-app-id")?.value || "").trim();
    const checked = kind === "handoff" && Array.isArray(verified?.items);
    $("handoff-verify-panel").hidden = !checked;
    if (checked) {
      $("handoff-verify-panel").dataset.verified = String(Boolean(verified.verified));
      setText("handoff-verify-summary", withButtonName((locale === "ko" && verified.summary_ko) || verified.summary, resume, locale));
      $("handoff-verify-list").replaceChildren(...verified.items.map(item => {
        const li = document.createElement("li"), name = document.createElement("span"), tag = document.createElement("span");
        li.className = "handoff-verify-item";
        li.dataset.verified = String(Boolean(item.verified));
        name.textContent = `${item.verified ? "✓" : "○"} ${item.label || ""}`;
        tag.className = "handoff-tag";
        tag.textContent = item.required ? (locale === "ko" ? "필수" : "required") : (locale === "ko" ? "선택" : "optional");
        li.append(name, tag);
        return li;
      }));
    }
    const error = typeof diag?.error_detail === "string" ? diag.error_detail.trim() : "";
    const more = $("failure-more"), moreKey = JSON.stringify([kind, error, command]);
    more.hidden = !error && !command;
    if (more.dataset.key !== moreKey) { more.dataset.key = moreKey; more.open = Boolean(error) && !command; }
    setText("failure-more-title", text(command ? "moreGuidance" : "failureErrorDetailTitle"));
    $("failure-more-text").hidden = !command;
    setText("failure-more-text", command ? guidance : "");
    $("failure-error-detail-code").hidden = !error;
    setText("failure-error-detail-code", error);
  }
  // Loads the probe page in a hidden frame. A Hub without that page, or a blocked frame, gives no answer.
  function askBrowser() {
    return new Promise(resolve => {
      const frame = document.createElement("iframe");
      const finish = answer => { clearTimeout(limit); window.removeEventListener("message", listen); frame.remove(); resolve(answer); };
      const listen = event => {
        const answer = event.data?.fdaiConsoleProbe;
        if (event.source === frame.contentWindow && event.origin === window.location.origin && (answer === "ok" || answer === "fail")) finish(answer);
      };
      const limit = setTimeout(() => finish(""), 15000);
      // fdai-ignore: fdai-ql/client-postmessage-no-origin-check reason=listen accepts only this frame and only the origin of this page
      window.addEventListener("message", listen);
      frame.hidden = true;
      frame.title = "";
      frame.src = "/setup/console-probe";
      document.body.append(frame);
    });
  }
  async function checkConsoleAccess(url) {
    if (consoleAccess.busy) return;
    consoleAccess = { ...consoleAccess, url, busy: true };
    renderConsoleAccess(url);
    const [check, browser] = await Promise.all([request("console-access", undefined, 60000).catch(() => null), askBrowser()]);
    if (destroyed) return;
    consoleAccess = { url, busy: false, check, browser };
    // The page can show another installation by now.
    renderConsoleAccess(status?.deployment_ready ? safeConsole(status.console_url) : null);
  }
  function accessGuideCard(guide) {
    const el = (tag, value, className) => { const node = document.createElement(tag); node.textContent = value; if (className) node.className = className; return node; };
    const card = document.createElement("section");
    card.className = "access-guide";
    card.append(el("h4", guide.title), ...guide.paragraphs.map(value => el("p", value)));
    if (guide.code) card.append(el("pre", guide.code, "run-code"));
    if (guide.points.length) {
      const list = document.createElement("ul");
      list.append(...guide.points.map(value => el("li", value)));
      card.append(list);
    }
    if (guide.command) card.append(el("p", guide.commandTitle), el("pre", guide.command, "run-code"));
    return card;
  }
  function renderConsoleAccess(url) {
    const box = $("console-access");
    box.hidden = !url;
    if (!url) return;
    if (consoleAccess.url !== url && !consoleAccess.busy) { checkConsoleAccess(url); return; }
    const { busy, check, browser } = consoleAccess, key = JSON.stringify([url, busy, check, browser, locale]);
    if (box.dataset.key === key) return;
    box.dataset.key = key;
    const ko = locale === "ko", view = consoleAccessView(check, browser), known = !busy && check?.state === "checked";
    box.dataset.state = busy ? "busy" : view.state;
    $("console-access-again").disabled = busy;
    setText("console-access-title", busy ? (ko ? "이 PC에서 열리는지 확인하는 중" : "Checking whether it opens from this computer")
      : view.state === "ok" ? (ko ? "이 PC에서 열립니다" : "It opens from this computer")
      : view.state === "fail" ? (view.problems[0] === "not_ready" ? (ko ? "Console이 아직 준비되지 않았습니다" : "Console is not ready yet") : ko ? "이 PC에서는 아직 열리지 않습니다" : "It does not open from this computer yet")
      : (ko ? "이 PC에서 열리는지 확인하지 못했습니다" : "Could not check whether it opens from this computer"));
    const sub = busy ? (ko ? "이름 찾기, 연결, 응답을 차례로 봅니다. 최대 30초쯤 걸립니다." : "Name, connection and answer are checked in turn. This takes up to about 30 seconds.")
      : view.state === "fail" && view.problems.some(p => ["path", "name", "tls"].includes(p)) ? (ko ? "설치는 정상으로 끝났습니다. 사내 네트워크에서 아래 설정이 더 필요합니다." : "The installation is complete. The company network needs the settings below.") : "";
    $("console-access-sub").hidden = !sub;
    setText("console-access-sub", sub);
    const steps = known && view.state !== "ok" ? consoleAccessSteps(check, browser, locale) : [];
    $("console-access-steps").hidden = !steps.length;
    $("console-access-steps").replaceChildren(...steps.map(step => {
      const li = document.createElement("li"), mark = document.createElement("span"), label = document.createElement("span"), value = document.createElement("span");
      li.dataset.state = step.state;
      mark.className = "launch-mark";
      mark.setAttribute("aria-hidden", "true");
      label.textContent = step.label;
      value.textContent = step.text;
      li.append(mark, label, value);
      return li;
    }));
    const card = id => accessGuideCard(consoleAccessGuide(id, check, status?.guided_profile, locale));
    $("console-access-needed").replaceChildren(...(known ? view.needed.map(card) : []));
    const more = known && view.rest.length > 0, request = $("copy-console-access-request");
    $("console-access-more").hidden = !more;
    if (busy) $("console-access-more").open = false;
    setText("console-access-more-title", view.state === "ok" ? (ko ? "다른 PC에서 열리지 않는다면" : "If it does not open from another computer") : (ko ? "다른 원인과 안내 보기" : "Other causes and guidance"));
    $("console-access-rest").replaceChildren(...(more ? view.rest.map(card) : []));
    // The request is the main action while the network blocks, and one of the extras otherwise.
    const asked = view.problems.some(p => ["path", "name", "tls"].includes(p));
    if (asked) $("console-access-needed").after(request); else $("console-access-rest").after(request);
    request.hidden = !more;
  }
  function render() {
    const phase = status.phase;
    updateStepper(phase);
    renderProvisionStages();
    const progForSkeleton = resolveStageProgress();
    const hasRunForSkeleton = progForSkeleton.currentIdx >= 0 ||
      (status?.phase === "ready" && status?.deployment_ready) ||
      (Array.isArray(progForSkeleton.timings) && progForSkeleton.timings.some(t => t && t.start_time));
    $("skeleton").hidden = phase !== "working" || hasRunForSkeleton;
    $("status-live").setAttribute("aria-busy", String(phase === "working"));
    const isDryRunResult = isDryRunSuccess(status);
    const diagInfo = status?.last_failure_diagnosis;
    const isDryRunPolicyPause = Boolean(
      status?.execution?.dry_run === true &&
      status?.execution?.status === "failed" &&
      ["blocked", "failed"].includes(phase)
    );
    const kind = runKind(), isHandoffPause = kind === "handoff";
    // A dry run also stops for other reasons than a policy, such as an older version or another network mode.
    const dryRunKey = (policyKey, otherKey) => diagInfo?.category === "azure_policy_denied" ? policyKey : otherKey;
    const phaseKey = phase === "review" ? "reviewPhase" :
      isDryRunResult ? "dryRunVerified" :
      isDryRunPolicyPause ? dryRunKey("dryRunPolicyPhase", "dryRunStoppedPhase") :
      isHandoffPause ? "handoffPhase" :
      phase === "ready" && !status.deployment_ready ? "unverified" : phase;
    const visualPhase = connected ? (isDryRunResult ? "ready" : ((isHandoffPause || isDryRunPolicyPause) ? "review" : phase)) : "disconnected";
    setText("phase", text(connected ? phaseKey : "disconnected"));
    $("phase").dataset.phase = visualPhase;
    if ($("status-section")) $("status-section").dataset.phase = visualPhase;
    syncLiveTicker();
    setText("message", localizeMessage(status.message) || text(phase === "review" ? "reviewPhase" : phase));
    $("request-meta").hidden = phase === "working" || (!status.request_id && !status.error_code);
    $("request-id").textContent = status.request_id || "-";
    $("action-name").textContent = status.action || "-";
    $("error-row").hidden = !status.error_code;
    $("error-code").textContent = [status.error_code, diagInfo?.category].filter(Boolean).filter((code, i, all) => all.indexOf(code) === i).join(" · ");
    const targetSubId = typeof status.target_subscription_id === "string" ? status.target_subscription_id : "";
    if ($("target-sub-row")) {
      $("target-sub-row").hidden = !targetSubId;
      setText("target-sub-id", targetSubId);
    }
    if ($("error-code-message")) {
      const errMsg = bootstrapErrorMessage(status.error_code, locale);
      $("error-code-message").hidden = !errMsg;
      setText("error-code-message", errMsg || "");
    }
    renderBindExecution();
    $("observed").textContent = observedAt ? `${text("observed")}: ${observedAt.toLocaleString(locale === "ko" ? "ko-KR" : "en-US")}` : "";
    const accounts = JSON.stringify(status.accounts);
    if (accountKey !== accounts) {
      const chosenAcc = status.accounts[0];
      if (chosenAcc && $("tenant") && !$("tenant").value) {
        $("tenant").placeholder = chosenAcc.tenant_id;
      }
      accountKey = accounts;
    }
    const review = phase === "review" ? status.review : null;
    const nextKey = review ? JSON.stringify([status.request_id, review, locale])
      : isDryRunResult ? JSON.stringify([status.request_id, status.guided_profile, locale])
      : kind ? JSON.stringify([status.request_id, runTarget(), locale]) : "";
    if (nextKey && reviewKey !== nextKey) {
      if (review) {
        $("review-title").textContent = localizeReviewTitle(review.title);
        $("review-id").textContent = review.id;
        $("review-digest").textContent = review.digest;
        $("review-expires").textContent = review.expires_at;
        $("review-details").replaceChildren(...review.details.map(detail => {
          const item = document.createElement("li");
          item.textContent = localizeReviewDetail(detail);
          return item;
        }));
      }
      renderReviewTargetBlueprint(review || (kind ? { target: runTarget() } : null));
    }
    $("review-tech-details").hidden = !review;
    const newReview = Boolean(review) && !reviewKey.startsWith(JSON.stringify([status.request_id, review]).slice(0, -1));
    if (newReview) launchAsk = "";
    renderLaunch();
    if (kind) renderTargetSummary(runTarget(), networkTestView(status.network_test));
    renderRun(kind);
    if (newReview && !launchPreparing) $("review-heading").focus();
    placeLiveConsole();
    reviewKey = nextKey;
    const recovery = ["failed", "blocked", "interrupted"].includes(phase) || (phase === "unverified" && !isDryRunResult);
    const ready = connected && phase === "ready" && status.deployment_ready === true;
    $("ready-section").hidden = !ready;
    $("next-section").hidden = Boolean(review) || recovery || isDryRunResult || ready;
    const url = ready ? safeConsole(status.console_url) : null;
    const completionNotes = ready ? describeExecutionNotes(status.execution?.notes, locale) : [];
    const notesInsteadOfUrl = ready && !url && completionNotes.length > 0;
    if ($("execution-notes-box")) {
      $("execution-notes-box").hidden = completionNotes.length === 0;
      const notesKey = JSON.stringify(completionNotes);
      const list = $("execution-notes-list");
      if (list && list.dataset.key !== notesKey) {
        list.dataset.key = notesKey;
        list.replaceChildren(...completionNotes.map(note => {
          const li = document.createElement("li");
          li.textContent = note;
          return li;
        }));
      }
    }
    $("recovery-section").hidden = !recovery && !(ready && !url && !notesInsteadOfUrl);
    const aside = Boolean(kind) && !$("recovery-section").hidden;
    place("request-meta", aside ? "recovery-request-slot" : "request-meta-home");
    place("diagnostics-section", aside ? "recovery-diag-slot" : "diagnostics-home");
    renderOrphanAndStopSummary(recovery);
    $("console-link").removeAttribute("href");
    $("console-link").hidden = !url;
    if ($("console-origin-text")) {
      $("console-origin-text").hidden = !url;
      $("console-origin-text").textContent = url || "";
    }
    const isPrivate = privateAccess(ready ? status.message : "");
    const mode = status?.guided_profile?.network_access_mode || "public";
    const cidrs = String(status?.guided_profile?.console_allowed_cidrs || "").trim();
    const isHubReady = status?.guided_profile?.install_target === "lifecycle-hub";
    const limited = Boolean(ready && !isHubReady && mode === "private-backends" && cidrs);
    setText("ready-help", isPrivate || mode === "full-private" ? text("readyOpenPrivate") : limited ? text("readyOpenAllowed")(cidrs) : text("readyOpenPublic"));
    renderConsoleAccess(url);
    if ($("copy-console-url")) $("copy-console-url").hidden = !url;
    if (url) $("console-link").href = url;
    if ($("console-link")) {
      $("console-link").textContent = text(isHubReady ? "openLifecycleHub" : "openConsole");
    }
    if ($("copy-console-url")) {
      $("copy-console-url").textContent = text(isHubReady ? "copyLifecycleHubUrl" : "copyConsoleUrl");
    }
    if ($("console-ready-handoff")) {
      $("console-ready-handoff").hidden = isHubReady;
    }
    if (ready && !isHubReady) {
      const readyRg = status?.last_decision?.resource_group || status?.guided_profile?.effective_resource_group || status?.guided_profile?.resource_group || "";
      const readyRtRaw = (status?.last_decision?.runtime_platform || status?.guided_profile?.runtime_platform || "container-apps").toLowerCase();
      const readyIsAks = readyRtRaw === "aks";
      const readyChannel = status?.last_decision?.release_channel || status?.guided_profile?.release_channel || "RELEASE";
      if ($("next-direct-update")) {
        const qs = new URLSearchParams({ mode: "upgrade" });
        if (readyRg) qs.set("rg", readyRg);
        if (readyChannel) qs.set("channel", readyChannel);
        $("next-direct-update").href = `/deploy?${qs.toString()}`;
      }
      if ($("next-enroll-agent")) {
        $("next-enroll-agent").hidden = !readyIsAks;
      }
    }
    if ($("console-dns-link")) {
      const dnsLinkCli = ready && !isHubReady ? status?.console_dns_link_cli || "" : "";
      $("console-dns-link").hidden = !dnsLinkCli;
      $("console-dns-link-cli").textContent = dnsLinkCli;
    }
    if ($("console-pending-access")) {
      const accessCli = ready && !isHubReady ? status?.console_pending_access_cli || "" : "";
      $("console-pending-access").hidden = !accessCli;
      $("console-pending-access-cli").textContent = accessCli;
    }
    if ($("console-secret-expiry")) {
      // Only Container Apps sign people in with a client secret.
      const runtime = status?.last_decision?.runtime_platform || status?.guided_profile?.runtime_platform || "container-apps";
      $("console-secret-expiry").hidden = !ready || isHubReady || runtime.toLowerCase() === "aks";
    }
    const ownerHandoff = status?.console_owner_handoff;
    if ($("console-owner-handoff-section")) {
      const showOwnerHandoff = Boolean(ready && !isHubReady && ownerHandoff && ownerHandoff.assigned === false && ownerHandoff.grant_cli);
      $("console-owner-handoff-section").hidden = !showOwnerHandoff;
      if (showOwnerHandoff && $("console-owner-handoff-cli")) {
        $("console-owner-handoff-cli").textContent = ownerHandoff.grant_cli;
        const signInSetup = ownerHandoff.app_setup_required === true || ownerHandoff.continue_required === true;
        $("console-sign-in-finish").hidden = ownerHandoff.continue_required !== true;
        $("console-sign-in-app").hidden = Boolean(ownerHandoff.entra_app_id);
        const hint = ownerHandoff.grant_cli.includes("<USER_OBJECT_ID>") ? ` ${text("consoleOwnerPlaceholderHint")}` : "";
        $("console-owner-handoff-heading").textContent = text(signInSetup ? "consoleSignInSetupTitle" : "consoleOwnerHandoffTitle");
        $("console-owner-handoff-desc").textContent = text(ownerHandoff.continue_required ? "consoleSignInMissingDesc" : signInSetup ? "consoleSignInSetupDesc" : "consoleOwnerHandoffDesc") + hint;
      }
    }
    if ($("console-ip-allowlist-notice-section")) {
      $("console-ip-allowlist-notice-section").hidden = !limited;
      setText("console-ip-allowlist-count", cidrs);
      if (limited) {
        const rgName = status?.guided_profile?.effective_resource_group || status?.guided_profile?.resource_group || "<RESOURCE_GROUP>";
        const planned = Array.isArray(status?.guided_profile?.planned_resources) ? status.guided_profile.planned_resources : [];
        const caConsole = planned.find(r => r && r.key === "ca_console")?.name || "<CONSOLE_CONTAINER_APP>";
        const isAks = status?.guided_profile?.runtime_platform === "aks";
        const subFlag = targetSubscription() ? ` --subscription "${targetSubscription().id}"` : "";
        const cliSnippet = isAks
          ? `# Active Console allowlist CIDRs: ${cidrs}\n# Inspect or update AKS LoadBalancer loadBalancerSourceRanges:\nkubectl -n fdai get svc fdai-console-v1 -o jsonpath='{.spec.loadBalancerSourceRanges}'\n`
          : `# Active Console allowlist CIDRs: ${cidrs}\n# 1) Inspect current IP rules:\naz containerapp ingress access-restriction list -g "${rgName}" -n "${caConsole}"${subFlag} -o table\n# 2) Add your PC/office browser public IP (check https://ifconfig.me on your browser):\naz containerapp ingress access-restriction set -g "${rgName}" -n "${caConsole}"${subFlag} --rule-name allow-office --ip-address "<YOUR_BROWSER_PUBLIC_IP>/32" --action Allow\n# 3) Or remove IP restriction (Console remains protected by Entra ID Easy Auth):\naz containerapp ingress access-restriction remove -g "${rgName}" -n "${caConsole}"${subFlag} --rule-name allow-cidr-1`;
        $("console-ip-allowlist-cli").textContent = cliSnippet;
      }
    }
    const steps = ["console-owner-handoff-section", "console-dns-link", "console-pending-access", "ready-open"].filter(id => id === "ready-open" ? url : !$(id).hidden);
    $("ready-open").hidden = !url;
    $("ready-card").hidden = !ready || steps.length === 0;
    $("ready-card").dataset.single = String(steps.length === 1 && Boolean(url));
    steps.forEach((id, i) => { $(id).querySelector(".run-step-num").textContent = String(i + 1); });
    setText("ready-title", steps.length > 1 || !url ? text("readyTasks")(steps.length) : text(isHubReady ? "readyStartHub" : "readyStart"));
    const hubHandoff = status?.hub_entra_handoff;
    if ($("hub-entra-handoff-section")) {
      $("hub-entra-handoff-section").hidden = !(ready && isHubReady && hubHandoff);
      if (ready && isHubReady && hubHandoff) {
        const bound = Boolean(hubHandoff.entra_bound);
        if ($("hub-handoff-status-badge")) {
          $("hub-handoff-status-badge").textContent = text(bound ? "hubHandoffBound" : "hubHandoffPending");
          $("hub-handoff-status-badge").dataset.phase = bound ? "ready" : "review";
        }
        if ($("hub-handoff-desc")) {
          $("hub-handoff-desc").textContent = text(bound ? "hubHandoffDescBound" : "hubHandoffDesc");
        }
        if ($("hub-handoff-redirect-uri")) {
          $("hub-handoff-redirect-uri").textContent = hubHandoff.redirect_uri || url || "-";
        }
        if ($("hub-handoff-scope")) {
          $("hub-handoff-scope").textContent = hubHandoff.required_scope || "api://<APP_CLIENT_ID>/Hub.Operator";
        }
        if ($("hub-bind-tenant-id") && !$("hub-bind-tenant-id").value) {
          const activeTid = hubHandoff.entra_tenant_id || status?.accounts?.[0]?.tenant_id || "";
          if (activeTid) $("hub-bind-tenant-id").value = activeTid;
        }
        if ($("hub-bind-client-id") && !$("hub-bind-client-id").value && hubHandoff.entra_client_id) {
          $("hub-bind-client-id").value = hubHandoff.entra_client_id;
        }
      }
    }
    $("console-unavailable").hidden = Boolean(url) || notesInsteadOfUrl;
    syncGuidedProfileControls();
    controls();
    renderTelemetryAndArch();
    updateEditionHint();
    const diag = ["failed", "handoff"].includes(kind) ? status?.last_failure_diagnosis : null;
    const diagMissingTags = Array.isArray(diag?.missing_tags) ? diag.missing_tags.filter(t => typeof t === "string" && t.trim()) : [];
    const diagAllowedTagValues = (diag?.allowed_tag_values && typeof diag.allowed_tag_values === "object" && !Array.isArray(diag.allowed_tag_values))
      ? diag.allowed_tag_values
      : {};
    const allowedTagEntries = Object.entries(diagAllowedTagValues)
      .filter(([k, vals]) => typeof k === "string" && k.trim() && Array.isArray(vals) && vals.length > 0);
    const diagAllowedLocations = Array.isArray(diag?.allowed_locations)
      ? diag.allowed_locations.filter(l => typeof l === "string" && l.trim())
      : [];
    const diagRecNetworkMode = typeof diag?.recommended_network_mode === "string" && diag.recommended_network_mode.trim()
      ? diag.recommended_network_mode.trim()
      : "";
    const doneCount = Number(status?.telemetry?.resume_checkpoint?.completed_count || 0);
    const canAdjustRegionInline = isDryRunPolicyPause || doneCount === 0;
    const completedList = Array.isArray(status?.execution?.completed_stages) ? status.execution.completed_stages : [];
    const canAdjustNetworkInline = isDryRunPolicyPause || !completedList.some(s => ["acr_images", "database", "runtime_infra"].includes(s));
    const showTagRecovery = Boolean(diag && diag.category === "azure_policy_denied" && (diagMissingTags.length > 0 || allowedTagEntries.length > 0));
    const showRegionRecovery = Boolean(diag && diag.category === "azure_policy_denied" && diagAllowedLocations.length > 0 && canAdjustRegionInline);
    const showNetworkRecovery = Boolean(diag && diag.category === "azure_policy_denied" && diagRecNetworkMode && canAdjustNetworkInline);
    const hasInlineAdjustable = showTagRecovery || showRegionRecovery || showNetworkRecovery;
    const tagRecBox = $("failure-tag-recovery-box");
    if (tagRecBox) {
      tagRecBox.hidden = !showTagRecovery;
      if (showTagRecovery && $("recovery-resource-tags")) {
        const allowedSig = allowedTagEntries.map(([k, vals]) => `${k}:${vals.join("/")}`).join(";");
        const diagKey = `${status?.execution?.job_id || ""}|${diagMissingTags.join(",")}|${allowedSig}`;
        if (diagKey !== lastRecoveryTagDiagKey) {
          lastRecoveryTagDiagKey = diagKey;
          recoveryTagsManuallyEdited = false;
          if ($("recovery-tags-error")) {
            $("recovery-tags-error").hidden = true;
            $("recovery-tags-error").textContent = "";
          }
        }
        if (!recoveryTagsManuallyEdited && document.activeElement !== $("recovery-resource-tags")) {
          const baseTags = (status?.guided_profile?.resource_tags_text || $("resource-tags")?.value || "").trim();
          $("recovery-resource-tags").value = mergeTagKeysIntoTemplate(baseTags, diagMissingTags);
        }
        const allowedBox = $("recovery-tags-allowed");
        if (allowedBox) {
          allowedBox.hidden = allowedTagEntries.length === 0;
          allowedBox.textContent = "";
          if (allowedTagEntries.length > 0) {
            const currentMap = new Map();
            String($("recovery-resource-tags").value || "").split(/[,;\r\n]+/).map(s => s.trim()).filter(Boolean).forEach(part => {
              const eq = part.indexOf("=");
              if (eq > 0) currentMap.set(part.slice(0, eq).trim().toLowerCase(), part.slice(eq + 1).trim());
            });
            allowedTagEntries.forEach(([tagKey, vals]) => {
              const group = document.createElement("div");
              group.className = "recovery-tag-group";
              const lbl = document.createElement("span");
              lbl.className = "recovery-tag-group-label";
              lbl.textContent = locale === "ko" ? `${tagKey} 허용 값:` : `${tagKey} allowed:`;
              group.append(lbl);
              vals.forEach(rawVal => {
                const val = String(rawVal || "").trim();
                if (!val) return;
                const chip = document.createElement("button");
                chip.type = "button";
                chip.className = "recovery-tag-chip";
                if (currentMap.get(tagKey.toLowerCase()) === val) chip.classList.add("is-selected");
                chip.textContent = val;
                chip.addEventListener("click", () => {
                  const inp = $("recovery-resource-tags");
                  if (!inp) return;
                  recoveryTagsManuallyEdited = true;
                  inp.value = setTagKeyValueInTemplate(inp.value, tagKey, val);
                  group.querySelectorAll(".recovery-tag-chip").forEach(btn => {
                    btn.classList.toggle("is-selected", btn === chip);
                  });
                  const errEl = $("recovery-tags-error");
                  if (errEl) {
                    const ok = isValidResourceTagsClient(inp.value, true);
                    errEl.hidden = ok;
                    errEl.textContent = ok ? "" : text("recoveryTagsIncomplete");
                  }
                  inp.focus();
                });
                group.append(chip);
              });
              allowedBox.append(group);
            });
          }
        }
      }
      if (!showTagRecovery && $("recovery-tags-error")) {
        $("recovery-tags-error").hidden = true;
        $("recovery-tags-error").textContent = "";
      }
    }
    const extraDiagKey = `${status?.execution?.job_id || ""}|${diagAllowedLocations.join(",")}|${diagRecNetworkMode}`;
    if (extraDiagKey !== lastRecoveryExtraDiagKey) {
      lastRecoveryExtraDiagKey = extraDiagKey;
      recoveryRegionManuallyEdited = false;
      recoveryNetworkManuallyEdited = false;
    }
    const regRecBox = $("failure-region-recovery-box");
    if (regRecBox) {
      regRecBox.hidden = !showRegionRecovery;
      if (showRegionRecovery && $("recovery-region")) {
        const sel = $("recovery-region");
        const supportedRegions = Array.isArray(status?.supported_matrix?.regions)
          ? status.supported_matrix.regions.map(r => String(r || "").toLowerCase())
          : [];
        const filteredLocs = supportedRegions.length > 0
          ? diagAllowedLocations.filter(loc => supportedRegions.includes(String(loc || "").toLowerCase()))
          : diagAllowedLocations;
        const choices = filteredLocs.length > 0 ? filteredLocs : diagAllowedLocations;
        const prevVal = recoveryRegionManuallyEdited ? sel.value : (choices[0] || status?.guided_profile?.region || "");
        sel.textContent = "";
        choices.forEach(loc => {
          const opt = document.createElement("option");
          opt.value = loc;
          opt.textContent = loc;
          sel.append(opt);
        });
        if (prevVal && choices.includes(prevVal)) {
          sel.value = prevVal;
        }
      }
    }
    const netRecBox = $("failure-network-recovery-box");
    if (netRecBox) {
      netRecBox.hidden = !showNetworkRecovery;
      if (showNetworkRecovery && $("recovery-network-mode") && !recoveryNetworkManuallyEdited) {
        $("recovery-network-mode").value = diagRecNetworkMode || "private-backends";
      }
    }
    const applyBtn = $("apply-recovery-continue");
    applyBtn.hidden = !hasInlineAdjustable;
    if (recoveryNeedsNewPlan()) applyBtn.textContent = text("applyNewNetworkPlan");
    else if (isDryRunPolicyPause) applyBtn.textContent = text("applyContinueDryRun");
    else applyBtn.textContent = text("applyContinueResume");
    renderStopCard(kind, hasInlineAdjustable);
    if (onStatusChange) onStatusChange(status);
    refreshPreflightAndLogs();
  }
  function validStatus(value) {
    const nullableString = item => item === null || typeof item === "string";
    if (!value || !["idle", "working", "review", "ready", "unverified", "blocked", "failed", "interrupted"].includes(value.phase) ||
      typeof value.csrf_token !== "string" || !value.csrf_token ||
      !nullableString(value.request_id) || !nullableString(value.action) || !nullableString(value.error_code) ||
      !nullableString(value.console_url) || typeof value.message !== "string" ||
      typeof value.deployment_ready !== "boolean" || !Array.isArray(value.accounts) ||
      !value.accounts.every(item => item && ["id", "name", "tenant_id"].every(key => typeof item[key] === "string"))) return false;
    const profile = value.guided_profile;
    const allowedDb = ["postgres-flex", "postgres-aks", "postgres-aca"];
    if (!profile || typeof profile.region !== "string" ||
      !Number.isSafeInteger(profile.monthly_cost_ceiling) ||
      profile.artifact_source !== "hub" || !allowedDb.includes(profile.database_placement) ||
      profile.approval_mode !== "continuous" || profile.trust_configured !== true) return false;
    const review = value.review;
    return review === null || (review && ["id", "digest", "title", "confirmation_required", "expires_at"]
      .every(key => typeof review[key] === "string") && Array.isArray(review.details) &&
      review.details.every(detail => typeof detail === "string") && Boolean(value.request_id));
  }
  function resolveRequestTimeoutMs(path, body) {
    if (typeof path === "string" && path.startsWith("preflight")) {
      // The read-only hub check may take up to two minutes.
      return (status?.guided_profile?.network_access_mode || "public") === "public" ? 45000 : 150000;
    }
    if (path === "actions") {
      const act = body && typeof body.action === "string" ? body.action : "";
      if (["refresh", "accounts", "login", "sign_in", "register_providers", "verify_handoff"].includes(act)) return 60000;
      return 30000;
    }
    return 15000;
  }
  async function request(path, body, timeoutMs, csrfRetried = false) {
    const effectiveTimeout = typeof timeoutMs === "number" && timeoutMs > 0
      ? timeoutMs
      : resolveRequestTimeoutMs(path, body);
    const options = { credentials: "same-origin", cache: "no-store", redirect: "error", signal: AbortSignal.timeout(effectiveTimeout) };
    if (body !== undefined) {
      options.method = "POST";
      options.body = JSON.stringify(body);
      const maxBodyBytes = path === "actions" ? 300 * 1024 : 16384;
      if (new TextEncoder().encode(options.body).byteLength > maxBodyBytes) {
        throw new Error(text(path === "actions" ? "tooLargeAction" : "tooLarge"));
      }
      options.headers = { "Content-Type": "application/json" };
      if (path !== "session") options.headers["X-FDAI-CSRF"] = csrf;
    }
    const response = await fetchImpl(`/setup/api/${path}`, options);
    let data;
    try { data = await response.json(); } catch { throw new Error(text("invalid")); }
    if (!response.ok) {
      if (
        response.status === 403 &&
        body !== undefined &&
        path !== "session" &&
        !csrfRetried &&
        data &&
        data.error === "invalid_or_missing_csrf_token"
      ) {
        const fresh = await request("status", undefined, 10000, true);
        if (validStatus(fresh) && fresh.csrf_token) {
          csrf = fresh.csrf_token;
          status = fresh;
          connected = true;
          return request(path, body, timeoutMs, true);
        }
      }
      if (response.status === 401) {
        throw new Error(text("auth"));
      }
      const code = typeof data?.error === "string" ? data.error : "";
      const known = bootstrapErrorMessage(code, locale);
      const serverMsg = locale === "ko"
        ? (typeof data?.message_ko === "string" ? data.message_ko : "")
        : (typeof data?.message === "string" ? data.message : "");
      const shown = serverMsg || known;
      const failure = new Error(shown ? `${shown}${code ? ` (${code})` : ""}` : (code || text("requestFailed")));
      failure.code = code;
      failure.data = data;
      throw failure;
    }
    return data;
  }
  function schedule() {
    clearTimeout(timer);
    if (destroyed) return;
    const pageHidden = isDocumentHidden();
    const needsPoll = status?.phase === "working" || status?.phase === "review" || networkTestRunning();
    if (!pageHidden && needsPoll && !pending && !authenticating) {
      timer = setTimeout(() => { if (!destroyed) loadStatus(false); }, status?.phase === "working" || status?.network_test?.job?.status === "running" ? 1500 : 5000);
    }
  }
  function loadStatus(isManual = false) {
    if (destroyed || pending || authenticating) return Promise.resolve();
    if (statusTask) return statusTask;
    const version = sessionVersion, commands = commandCount;
    statusTask = (async () => {
      if (isManual && $("refresh")) { loading = true; $("refresh").disabled = true; }
      try {
        const data = await request("status");
        if (destroyed || version !== sessionVersion) return;
        if (!validStatus(data)) throw new Error(text("invalid"));
        // This answer was on its way before the last command, so it describes the state before it.
        if (commands !== commandCount) return;
        allowedCidrsDiscarded = false;
        // A restarted Hub counts from 1 again, so the messages of this page move before its first line.
        if (data.log_seq < hubLogSeq()) { hubLogs = []; pageLogs.forEach(entry => { entry.seq %= 1; }); }
        status = data; csrf = data.csrf_token; connected = true; observedAt = new Date();
        if (noticeKey === "network") notice("");
        if (connectionLostAt) {
          addPageLog("info", text("connectionRestored")(Math.max(1, Math.round((Date.now() - connectionLostAt) / 1000))));
          connectionLostAt = 0;
        }
        const serverLang = data?.guided_profile?.default_lang;
        if (!userPickedLocale && (serverLang === "en" || serverLang === "ko") && locale !== serverLang) {
          locale = serverLang;
          localize();
        }
        render();
        loadLiveReleasesOnce();
      } catch (error) {
        if (version !== sessionVersion) return;
        if (connected) connectionLostAt = Date.now();
        connected = false;
        notice("network", error instanceof TypeError || error.name === "TimeoutError" ? "" : error.message);
        if (status) render();
        else {
          $("phase").textContent = text("disconnected"); $("message").textContent = text("network");
          $("skeleton").hidden = true; $("status-live").setAttribute("aria-busy", "false");
        }
      } finally { loading = false; statusTask = null; controls(); schedule(); }
    })();
    return statusTask;
  }
  let pendingAction = "";
  async function mutate(path, body) {
    if (pending || !connected) return;
    pending = true; commandCount += 1; pendingAction = body?.action || ""; clearTimeout(timer); notice(""); controls();
    const isReadOnlyRefresh = path === "actions" && (body?.action === "refresh" || body?.action === "accounts");
    let timedOutReadOnly = false;
    const stopAction = path === "abort" || (path === "actions" && ["cancel", "kill_orphan"].includes(body?.action));
    const clearsStopSummary = path === "decisions" ||
      (path === "actions" && ["install", "resume", "reset", "login", "bind_hub_entra"].includes(body?.action));
    try {
      const result = await request(path, body);
      if (stopAction && result && typeof result.stop_summary === "object" && result.stop_summary) {
        lastStopSummary = result.stop_summary;
      } else if (clearsStopSummary) {
        lastStopSummary = null;
      }
    }
    catch (error) {
      pendingBackTarget = null;
      const isTimeout = error instanceof TypeError || error.name === "TimeoutError";
      if (isReadOnlyRefresh && isTimeout) {
        timedOutReadOnly = true;
      } else {
        notice("uncertain", isTimeout ? text("uncertain") : error.message);
      }
    }
    finally {
      if (statusTask) await statusTask;
      pending = false;
      await loadStatus(false);
      if (afterResetNotice) {
        if (status?.phase === "idle") {
          notice(afterResetNotice);
          $("egress-mode")?.focus();
        }
        afterResetNotice = "";
      }
      if (timedOutReadOnly && !connected) {
        notice("network", text("network"));
      }
      controls();
    }
  }
  const action = (name, payload = {}) => mutate("actions", { action: name, payload });
  // `az login` already happened on this computer, so asking for it again would only be a detour.
  async function connectSignedInAccount() {
    const row = onlySignedInAccount(status?.detected_accounts);
    if (destroyed || !connected || !row || status.phase !== "idle" || status.request_id ||
        status.accounts?.length || $("managed-identity")?.checked) return;
    autoConnect = "running";
    await action("login", { workstation_account: { principal: row.principal, tenant_id: row.tenant_id }, check_sign_in: true });
    autoConnect = status?.accounts?.length ? "done" : "";
    controls();
  }
  let loadedStencilProfileJson = null;
  let lastPreflight = null;
  let lastLogs = [];
  let hubLogs = [], pageLogs = [], pageLogCount = 0, connectionLostAt = 0;
  let lastPfLogQueryKey = "";
  let lastPfRenderKey = "";
  let lastPfTargetKey = "";
  let logViewKey = "";
  let logFollowed = true, logResizeObserver = null;
  let shownLogSeqs = [];
  let lastLogQueryKey = "";
  let logRequestSeq = 0;
  let preflightRequestSeq = 0;

  // Checks and administrator commands of the previous target must not stay on the page: they name
  // another resource group.
  function dropPreflightRows() {
    if (!lastPreflight) return;
    lastPreflight = null;
    lastPfRenderKey = "";
    const li = document.createElement("li");
    li.className = "preflight-item";
    li.dataset.i18n = "preflightChecking";
    li.textContent = text("preflightChecking");
    $("preflight-list")?.replaceChildren(li);
    const pill = $("preflight-summary-pill");
    if (pill) {
      pill.dataset.status = "warn";
      pill.dataset.i18n = "preflightCheckingPill";
      pill.textContent = text("preflightCheckingPill");
    }
    syncNetworkCheckUi();
    renderLaunch();
  }

  // Also runs when the language changes, so the rows do not wait for the next answer of the Hub.
  function renderPreflightRows(pf) {
    const pfKey = JSON.stringify([locale, pf.toolchain, pf.toolchain_meta || null, pf.checks]);
    if (pfKey !== lastPfRenderKey) {
      lastPfRenderKey = pfKey;
      const tcWrap = $("toolchain-chips");
      if (tcWrap && Array.isArray(pf.toolchain_meta) && pf.toolchain_meta.length > 0) {
        tcWrap.replaceChildren(...pf.toolchain_meta.map(item => {
          const chip = document.createElement("span");
          chip.className = "tool-chip";
          const optionalMissing = !item.present && !item.required;
          if (optionalMissing) chip.dataset.optional = "true";
          const reasonText = (locale === "ko" && item.reason_ko) ? item.reason_ko : (item.reason || "");
          if (reasonText) chip.title = reasonText;
          const dot = document.createElement("span");
          dot.className = "pf-dot";
          dot.dataset.status = item.status || (item.present ? "pass" : (item.required ? "fail" : "optional"));
          dot.setAttribute("aria-hidden", "true");
          const lbl = document.createElement("span");
          lbl.textContent = item.tool;
          chip.append(dot, lbl);
          if (!item.present) {
            const tag = document.createElement("span");
            tag.className = "tool-chip-tag";
            tag.textContent = item.required
              ? (locale === "ko" ? "필수" : "req")
              : (locale === "ko" ? "선택" : "opt");
            chip.append(tag);
          }
          return chip;
        }));
      } else if (tcWrap && pf.toolchain && typeof pf.toolchain === "object") {
        tcWrap.replaceChildren(...Object.entries(pf.toolchain).map(([tool, present]) => {
          const chip = document.createElement("span");
          chip.className = "tool-chip";
          const dot = document.createElement("span");
          dot.className = "pf-dot";
          dot.dataset.status = present ? "pass" : "warn";
          dot.setAttribute("aria-hidden", "true");
          const lbl = document.createElement("span");
          lbl.textContent = tool;
          chip.append(dot, lbl);
          return chip;
        }));
      }
      const list = $("preflight-list");
      if (list && Array.isArray(pf.checks)) {
        const pill = $("preflight-summary-pill");
        if (pill) {
          const warns = pf.checks.filter(chk => chk && chk.status !== "pass" && chk.reference !== true).length;
          delete pill.dataset.i18n;
          pill.dataset.status = warns > 0 ? "warn" : "pass";
          pill.textContent = warns > 0
            ? (locale === "ko" ? `확인 필요 ${warns}건` : `${warns} to review`)
            : (locale === "ko" ? "점검 정상" : "All clear");
        }
        list.replaceChildren(...pf.checks.map(chk => {
          const li = document.createElement("li");
          li.className = "preflight-item";
          const dot = document.createElement("span");
          dot.className = "pf-dot";
          dot.dataset.status = chk.reference === true ? "optional" : (chk.status || "warn");
          dot.setAttribute("aria-hidden", "true");
          const body = document.createElement("div");
          const title = document.createElement("strong");
          title.textContent = (locale === "ko" && chk.label_ko) ? chk.label_ko : (chk.label || chk.id);
          if (chk.reference === true) title.textContent = `${text("referenceMark")}: ${title.textContent}`;
          if (chk.status === "unverified") title.textContent += ` · ${text("checkUnverified")}`;
          const detail = document.createElement("div");
          detail.className = "muted";
          detail.textContent = (locale === "ko" && chk.detail_ko) ? chk.detail_ko : (chk.detail || "");
          body.append(title, detail);
          if (Array.isArray(chk.suggested_rgs) && chk.suggested_rgs.length > 0) {
            const rgRow = document.createElement("div");
            rgRow.className = "pf-action-row";
            chk.suggested_rgs.forEach(rgName => {
              const btn = document.createElement("button");
              btn.type = "button";
              btn.className = "quiet pf-action-btn";
              btn.textContent = locale === "ko" ? `기존 RG 적용: ${rgName}` : `Use existing RG: ${rgName}`;
              btn.addEventListener("click", async () => {
                const rgInput = $("resource-group");
                if (rgInput) {
                  rgManuallyEdited = true;
                  rgResetToAuto = false;
                  rgInput.value = rgName;
                  rgInput.dispatchEvent(new Event("input", { bubbles: true }));
                }
                await action("configure", { resource_group: rgName });
                await refreshPreflightAndLogs(true);
              });
              rgRow.append(btn);
            });
            body.append(rgRow);
          }
          if (chk.id === "azure-readonly-policy-inspection") {
            const polOv = chk.recommended_overrides || {};
            const hasNetOverride = typeof polOv.network_access_mode === "string" && polOv.network_access_mode.trim().length > 0;
            const hasRegionOverride = typeof polOv.region === "string" && polOv.region.trim().length > 0;
            const polReqTags = Array.isArray(chk.policy_inspection?.required_tags)
              ? chk.policy_inspection.required_tags.filter(t => typeof t === "string" && t.trim())
              : [];
            const polAllowedTags = (chk.policy_inspection?.allowed_tag_values && typeof chk.policy_inspection.allowed_tag_values === "object")
              ? chk.policy_inspection.allowed_tag_values
              : {};
            const mergedPolicyTags = [...polReqTags];
            Object.keys(polAllowedTags).forEach(k => {
              if (k && !mergedPolicyTags.some(t => t.toLowerCase() === k.toLowerCase())) {
                mergedPolicyTags.push(k);
              }
            });
            if (mergedPolicyTags.length > 0) {
              detectedPolicyRequiredTags = mergedPolicyTags;
              const tagSummary = detectedPolicyRequiredTags.map(k => {
                const matchKey = Object.keys(polAllowedTags).find(ak => ak.toLowerCase() === k.toLowerCase());
                const vals = matchKey && Array.isArray(polAllowedTags[matchKey]) ? polAllowedTags[matchKey].filter(Boolean) : [];
                if (vals.length > 0) {
                  return locale === "ko" ? `${k} (허용: ${vals.join(", ")})` : `${k} (allowed: ${vals.join(", ")})`;
                }
                return k;
              }).join("; ");
              if ($("resource-tags-policy-hint") && $("resource-tags-policy-text")) {
                $("resource-tags-policy-hint").hidden = false;
                $("resource-tags-policy-text").textContent = locale === "ko"
                  ? `Azure Policy 필수 태그 감지: ${tagSummary}`
                  : `Azure Policy required tags detected: ${tagSummary}`;
              }
            } else {
              detectedPolicyRequiredTags = [];
              if ($("resource-tags-policy-hint")) {
                $("resource-tags-policy-hint").hidden = true;
              }
            }
            if (hasNetOverride || hasRegionOverride || polReqTags.length > 0) {
              const polRow = document.createElement("div");
              polRow.className = "pf-action-row";
              if (hasNetOverride || hasRegionOverride) {
                const applyBtn = document.createElement("button");
                applyBtn.type = "button";
                applyBtn.className = "secondary pf-action-btn";
                const parts = [];
                if (hasNetOverride) parts.push(polOv.network_access_mode);
                if (hasRegionOverride) parts.push(polOv.region);
                applyBtn.textContent = locale === "ko"
                  ? `정책 안전 설정 적용 (${parts.join(" · ")})`
                  : `Apply policy-safe settings (${parts.join(" · ")})`;
                applyBtn.addEventListener("click", async () => {
                  applyBtn.disabled = true;
                  try {
                    const patch = {};
                    if (hasNetOverride) {
                      patch.network_access_mode = polOv.network_access_mode;
                      const radio = qs(`input[name="network-access-mode"][value="${escapeAttrValue(polOv.network_access_mode)}"]`);
                      if (radio) {
                        radio.checked = true;
                        radio.dispatchEvent(new Event("change", { bubbles: true }));
                      }
                    }
                    if (hasRegionOverride) {
                      patch.region = polOv.region;
                      const regSel = $("region");
                      if (regSel) {
                        regSel.value = polOv.region;
                        regSel.dispatchEvent(new Event("change", { bubbles: true }));
                      }
                    }
                    await action("configure", patch);
                    await refreshPreflightAndLogs(true);
                  } finally {
                    applyBtn.disabled = false;
                  }
                });
                polRow.append(applyBtn);
              }
              if (polReqTags.length > 0) {
                const tagBtn = document.createElement("button");
                tagBtn.type = "button";
                tagBtn.className = "quiet pf-action-btn";
                tagBtn.textContent = locale === "ko"
                  ? `필수 태그 입력란에 채우기 (${detectedPolicyRequiredTags.join(", ")})`
                  : `Prefill required tags (${detectedPolicyRequiredTags.join(", ")})`;
                tagBtn.addEventListener("click", () => {
                  if (!navigateToStep(2)) return;
                  const inp = $("resource-tags");
                  if (inp) {
                    tagsManuallyEdited = true;
                    inp.value = mergeTagKeysIntoTemplate(inp.value, detectedPolicyRequiredTags);
                    focusField("resource-tags");
                  }
                });
                polRow.append(tagBtn);
              }
              body.append(polRow);
            }
          }
          if (chk.can_auto_fix && chk.id === "azure-resource-providers") {
            const fixRow = document.createElement("div");
            fixRow.className = "pf-action-row";
            const regBtn = document.createElement("button");
            regBtn.type = "button";
            regBtn.className = "secondary pf-action-btn";
            regBtn.textContent = locale === "ko" ? "미등록 RP 지금 등록" : "Register missing RPs now";
            regBtn.addEventListener("click", async () => {
              regBtn.disabled = true;
              regBtn.textContent = locale === "ko" ? "RP 등록 요청 중..." : "Registering RPs...";
              try {
                await action("register_providers");
                await refreshPreflightAndLogs(true);
              } finally {
                regBtn.disabled = false;
              }
            });
            fixRow.append(regBtn);
            body.append(fixRow);
          }
          if (typeof chk.action_commands === "string" && chk.action_commands.trim()) {
            const cmdWrap = document.createElement("div");
            cmdWrap.className = "pf-cmd-box";
            const cmdHead = document.createElement("div");
            cmdHead.className = "pf-cmd-head";
            const cmdLbl = document.createElement("span");
            cmdLbl.className = "muted";
            cmdLbl.textContent = locale === "ko" ? "권한 관리자용 1회 CLI 명령" : "1-time Admin CLI commands";
            const copyBtn = document.createElement("button");
            copyBtn.type = "button";
            copyBtn.className = "quiet pf-action-btn";
            copyBtn.textContent = locale === "ko" ? "CLI 복사" : "Copy CLI";
            copyBtn.addEventListener("click", async () => {
              try {
                await navigator.clipboard.writeText(chk.action_commands);
                copyBtn.textContent = locale === "ko" ? "복사됨 ✓" : "Copied ✓";
                setTimeout(() => { copyBtn.textContent = locale === "ko" ? "CLI 복사" : "Copy CLI"; }, 1800);
              } catch { /* ignore clipboard errors */ }
            });
            const pre = document.createElement("pre");
            pre.className = "pf-cmd-pre";
            pre.textContent = chk.action_commands;
            cmdHead.append(cmdLbl, copyBtn);
            cmdWrap.append(cmdHead, pre);
            body.append(cmdWrap);
          }
          li.append(dot, body);
          return li;
        }));
      }
    }
  }

  async function refreshPreflightAndLogs(force = false) {
    // The hub check asks for the rows itself, so the same reads do not run twice.
    if (destroyed || !connected || (checkingNetwork && !force)) return;
    refreshLogs(Boolean(force));
    const targetKey = JSON.stringify([
      status?.guided_profile?.region, status?.guided_profile?.runtime_platform,
      status?.guided_profile?.database_placement, status?.guided_profile?.edition,
      status?.guided_profile?.resource_group, status?.guided_profile?.effective_vnet_name,
      status?.guided_profile?.vnet_cidr, status?.guided_profile?.console_entra_app_id || "",
      status?.guided_profile?.naming || null, status?.target_subscription_id || "",
      status?.guided_profile?.network_access_mode, status?.guided_profile?.egress_mode,
      status?.guided_profile?.hub_vnet_id, status?.guided_profile?.egress_next_hop_ip,
      status?.guided_profile?.hub_peering_name, status?.guided_profile?.fdai_peering_name,
      status?.guided_profile?.observe_scope, status?.guided_profile?.observe_management_group,
      status?.guided_profile?.observe_resource_groups, status?.guided_profile?.observe_targets, status?.guided_profile?.ai_model,
    ]);
    const queryKey = JSON.stringify([
      // A running job adds log lines all the time. They do not change the checks.
      status?.phase, status?.phase === "working" || networkTestRunning() ? "" : status?.log_count, status?.accounts?.length || 0,
      targetKey, locale,
    ]);
    if (!force && queryKey === lastPfLogQueryKey) return;
    if (targetKey !== lastPfTargetKey) {
      lastPfTargetKey = targetKey;
      dropPreflightRows();
    }
    lastPfLogQueryKey = queryKey;
    const reqSeq = ++preflightRequestSeq;
    try {
      const pf = await request(force ? `preflight?refresh=${force === "network" ? "network" : "1"}` : "preflight");
      if (destroyed || reqSeq !== preflightRequestSeq) return;
      lastPreflight = pf;
      syncNetworkCheckUi();
      renderLaunch();
      renderPreflightRows(pf);
      renderLaunch();
    } catch {
      // Ask again on the next refresh, because the old rows may be gone.
      if (reqSeq === preflightRequestSeq) lastPfLogQueryKey = "";
    }
  }

  const hubLogSeq = () => Math.max(Number(status?.log_seq) || 0, hubLogs[hubLogs.length - 1]?.seq || 0);
  function addPageLog(level, message) {
    pageLogCount += 1;
    pageLogs = [...pageLogs, { seq: hubLogSeq() + pageLogCount / 1e6, level, stage: "browser", message, timestamp: new Date().toISOString() }].slice(-50);
    showLogs();
  }
  function showLogs() {
    const level = $("log-level-filter")?.value || "all";
    lastLogs = withPageLogs(hubLogs, pageLogs, level);
    renderLogRows(`${level}:${locale}`);
  }
  async function refreshLogs(force = false) {
    const lvl = $("log-level-filter")?.value || "all";
    const queryKey = JSON.stringify([status?.phase, status?.log_seq ?? status?.log_count, lvl, locale]);
    if (!force && queryKey === lastLogQueryKey) return;
    lastLogQueryKey = queryKey;
    const reqSeq = ++logRequestSeq;
    try {
      const data = await request(`logs?level=${encodeURIComponent(lvl)}`);
      if (destroyed || reqSeq !== logRequestSeq) return;
      hubLogs = (Array.isArray(data.entries) ? data.entries : []).map((e, i) => (Number.isFinite(e.seq) ? e : { ...e, seq: i + 1 }));
      showLogs();
    } catch { /* ignore transient log errors */ }
  }
  function renderLogRows(viewKey) {
    const stream = $("bootstrap-log-stream");
    if (!stream) return;
    if (viewKey !== logViewKey) {
      logViewKey = viewKey;
      shownLogSeqs = [];
      stream.replaceChildren();
    }
    const { drop, add } = logRowChange(shownLogSeqs, lastLogs);
    const titles = {
      ...text("logSource"),
      ...Object.fromEntries(getCanonicalStageCatalog().map(st => [st.id, locale === "ko" ? st.koTitle : st.enTitle])),
    };
    let previousStage = drop < shownLogSeqs.length ? stream.lastChild?.dataset.stage : "";
    for (let i = 0; i < drop; i += 1) stream.firstChild?.remove();
    stream.append(...add.map(e => {
      const row = document.createElement("div");
      row.className = "log-row";
      row.dataset.level = e.level || "info";
      row.dataset.stage = e.stage;
      // The stage name shows once, above the first of its lines.
      row.dataset.first = String(e.stage !== previousStage);
      previousStage = e.stage;
      const part = (tag, name, value) => {
        const el = document.createElement(tag);
        el.className = name;
        el.textContent = value;
        return el;
      };
      const time = part("time", "log-time", formatIsoHms(e.timestamp) || e.timestamp);
      time.dateTime = e.timestamp;
      const message = part("span", "log-message", e.message);
      if (e.level === "warn" || e.level === "error") message.prepend(part("b", "log-level", e.level.toUpperCase()), " ");
      row.append(time, " ", part("span", "log-stage", titles[e.stage] || e.stage), " ", message);
      return row;
    }));
    shownLogSeqs = [...shownLogSeqs.slice(drop), ...add.map(e => e.seq)];
    $("live-console-empty").hidden = lastLogs.length > 0;
    if (!logFollowed && add.length) $("live-console-follow").hidden = false;
    renderLiveTail();
    keepLogEndInView();
  }
  // New lines scroll into view only while the reader is at the end of the log.
  function keepLogEndInView() {
    const body = $("live-console-body");
    if (body && logFollowed) body.scrollTop = body.scrollHeight;
  }

  function dryRunCheckRow(chk) {
    const li = document.createElement("li");
    li.className = "preflight-item";
    const dot = document.createElement("span");
    dot.className = "pf-dot";
    dot.dataset.status = chk.reference === true ? "optional" : (chk.status || "warn");
    dot.setAttribute("aria-hidden", "true");
    const body = document.createElement("div");
    const title = document.createElement("strong");
    title.textContent = (locale === "ko" && chk.label_ko) ? chk.label_ko : (chk.label || chk.id);
    const detail = document.createElement("div");
    detail.className = "muted";
    detail.textContent = (locale === "ko" && chk.detail_ko) ? chk.detail_ko : (chk.detail || "");
    body.append(title, detail);
    if (chk.id === "entra-app-registration") {
      const navRow = document.createElement("div");
      navRow.className = "pf-action-row";
      const navBtn = document.createElement("button");
      navBtn.type = "button";
      navBtn.className = "quiet pf-action-btn";
      navBtn.textContent = locale === "ko"
        ? "2단계에서 사전 Entra App ID 입력"
        : "Enter pre-provisioned Entra App ID in Step 2";
      navBtn.addEventListener("click", () => {
        navigateToStep(2);
        focusField("console-entra-app-id");
      });
      navRow.append(navBtn);
      body.append(navRow);
    }
    if (typeof chk.action_commands === "string" && chk.action_commands.trim()) {
      const cmdWrap = document.createElement("div");
      cmdWrap.className = "pf-cmd-box";
      const cmdHead = document.createElement("div");
      cmdHead.className = "pf-cmd-head";
      const cmdLbl = document.createElement("span");
      cmdLbl.className = "muted";
      cmdLbl.textContent = locale === "ko" ? "권한 관리자용 1회 CLI 명령" : "1-time Admin CLI commands";
      const copyBtn = document.createElement("button");
      copyBtn.type = "button";
      copyBtn.className = "quiet pf-action-btn";
      copyBtn.textContent = locale === "ko" ? "CLI 복사" : "Copy CLI";
      copyBtn.addEventListener("click", async () => {
        try {
          await navigator.clipboard.writeText(chk.action_commands);
          copyBtn.textContent = locale === "ko" ? "복사됨 ✓" : "Copied ✓";
          setTimeout(() => { copyBtn.textContent = locale === "ko" ? "CLI 복사" : "Copy CLI"; }, 1800);
        } catch { /* ignore clipboard errors */ }
      });
      const pre = document.createElement("pre");
      pre.className = "pf-cmd-pre";
      pre.textContent = chk.action_commands;
      cmdHead.append(cmdLbl, copyBtn);
      cmdWrap.append(cmdHead, pre);
      body.append(cmdWrap);
    }
    li.append(dot, body);
    return li;
  }
  function updateEditionHint() {
    const ed = $("edition-select")?.value || status?.guided_profile?.edition || "lite-observe-alert";
    if ($("rail-edition-val")) $("rail-edition-val").textContent = ed;
    if ($("edition-entitlement-note")) {
      const key = ed === "lite-observe-alert" ? "editionLiteHint" : "editionSignedHint";
      $("edition-entitlement-note").dataset.i18n = key;
      $("edition-entitlement-note").textContent = text(key);
    }
  }

  let lastSupportLogPayload = null;
  function copyTextReliable(val) {
    if (!val) return Promise.resolve(false);
    if (navigator.clipboard && typeof navigator.clipboard.writeText === "function") {
      return navigator.clipboard.writeText(val).then(() => true).catch(() => copyTextFallback(val));
    }
    return Promise.resolve(copyTextFallback(val));
  }
  function copyTextFallback(val) {
    try {
      const ta = document.createElement("textarea");
      ta.value = val;
      ta.setAttribute("readonly", "");
      ta.style.position = "fixed";
      ta.style.top = "-9999px";
      ta.style.opacity = "0";
      document.body.appendChild(ta);
      ta.focus();
      ta.select();
      const ok = document.execCommand("copy");
      ta.remove();
      return Boolean(ok);
    } catch {
      return false;
    }
  }
  function copyWithFeedback(btnOrId, val, copiedKey, resetKey) {
    if (!val) return;
    const resolveBtn = () => (typeof btnOrId === "string" ? $(btnOrId) : btnOrId);
    const btn = resolveBtn();
    const fallbackLabel = btn ? btn.textContent : "";
    copyTextReliable(val).then((ok) => {
      const targetBtn = resolveBtn();
      if (!targetBtn) return;
      const doneLabel = copiedKey ? text(copiedKey) : text("copiedConsoleUrl");
      targetBtn.textContent = ok ? doneLabel : text("supportLogCopyFailed");
      setTimeout(() => {
        const b = resolveBtn();
        if (!b) return;
        const rk = resetKey || b.dataset?.i18n;
        b.textContent = rk ? text(rk) : fallbackLabel;
      }, 2000);
    });
  }
  function formatMaskingPill(stats) {
    if (!stats || typeof stats !== "object") return text("supportLogMaskDefault");
    const total = Number(stats.total || 0);
    if (total <= 0) {
      return locale === "ko" ? "자동 마스킹 적용됨 (민감정보 없음)" : "Auto-masked (no sensitive tokens)";
    }
    const parts = [];
    if (stats.secrets) parts.push(locale === "ko" ? `시크릿 ${stats.secrets}` : `secrets ${stats.secrets}`);
    const ids = Number(stats.uuids || 0) + Number(stats.identifiers || 0);
    if (ids) parts.push(locale === "ko" ? `식별자 ${ids}` : `IDs ${ids}`);
    if (stats.emails) parts.push(locale === "ko" ? `이메일 ${stats.emails}` : `emails ${stats.emails}`);
    if (stats.ips) parts.push(`IP ${stats.ips}`);
    if (stats.hosts) parts.push(locale === "ko" ? `호스트 ${stats.hosts}` : `hosts ${stats.hosts}`);
    const detail = parts.length ? ` (${parts.join(" · ")})` : "";
    return locale === "ko"
      ? `자동 마스킹 · ${total}건 치환${detail}`
      : `Auto-masked · ${total} masked${detail}`;
  }
  function activeSupportLogText() {
    if (!lastSupportLogPayload) return "";
    const fmt = $("support-log-format")?.value || "text";
    if (fmt === "json") {
      return JSON.stringify(lastSupportLogPayload.structured || lastSupportLogPayload, null, 2);
    }
    return String(lastSupportLogPayload.text || "");
  }
  function renderSupportLogPreview() {
    const pre = $("support-log-preview");
    const pill = $("support-log-mask-pill");
    if (pill) pill.textContent = formatMaskingPill(lastSupportLogPayload?.masking_stats);
    if (pre) pre.textContent = activeSupportLogText() || text("supportLogUnavailable");
  }
  async function loadSupportLog() {
    const pre = $("support-log-preview");
    if (pre && !lastSupportLogPayload) pre.textContent = text("supportLogLoading");
    const lvl = $("support-log-level")?.value || "all";
    try {
      lastSupportLogPayload = await request(`support-log?level=${encodeURIComponent(lvl)}`);
      renderSupportLogPreview();
    } catch {
      if (pre) pre.textContent = text("supportLogUnavailable");
    }
  }
  function openSupportLogDrawer() {
    const drawer = $("support-log-drawer");
    if (!drawer) return;
    drawer.hidden = false;
    loadSupportLog();
    $("support-log-copy")?.focus({ preventScroll: true });
  }
  function closeSupportLogDrawer() {
    const drawer = $("support-log-drawer");
    if (drawer) drawer.hidden = true;
  }
  if ($("open-support-log")) $("open-support-log").addEventListener("click", openSupportLogDrawer);
  if ($("support-log-close")) $("support-log-close").addEventListener("click", closeSupportLogDrawer);
  if ($("support-log-drawer")) {
    $("support-log-drawer").addEventListener("click", (ev) => {
      if (ev.target === $("support-log-drawer")) closeSupportLogDrawer();
    });
  }
  if ($("support-log-level")) $("support-log-level").addEventListener("change", () => loadSupportLog());
  if ($("support-log-format")) $("support-log-format").addEventListener("change", () => renderSupportLogPreview());
  async function downloadInstallLog(part) {
    const missing = $("install-log-missing");
    missing.hidden = true;
    try {
      const response = await fetchImpl(`/setup/api/install-log?part=${part}`, { credentials: "same-origin", cache: "no-store", redirect: "error", signal: AbortSignal.timeout(30000) });
      if (!response.ok) throw new Error(String(response.status));
      const name = /filename="([^"]+)"/.exec(response.headers.get("content-disposition") || "")?.[1] || `fdai-install-${part}.txt`;
      downloadFile(name, await response.text(), "text/plain;charset=utf-8");
    } catch { missing.hidden = false; }
  }
  $("install-log-report")?.addEventListener("click", () => downloadInstallLog("report"));
  $("install-log-full")?.addEventListener("click", () => downloadInstallLog("log"));
  if ($("support-log-refresh")) $("support-log-refresh").addEventListener("click", () => loadSupportLog());
  if ($("support-log-copy")) {
    $("support-log-copy").addEventListener("click", () => {
      const content = activeSupportLogText();
      if (content) copyWithFeedback("support-log-copy", content, "supportLogCopied", "supportLogCopy");
    });
  }
  if (!embedded) {
    document.addEventListener("keydown", (ev) => {
      if (ev.key === "Escape" && $("support-log-drawer") && !$("support-log-drawer").hidden) {
        ev.preventDefault();
        closeSupportLogDrawer();
      }
    }, listenerOpts);
  }
  if ($("edition-select")) {
    $("edition-select").addEventListener("change", () => {
      editionManuallyEdited = true;
      updateEditionHint();
      renderTelemetryAndArch();
    });
  }
  for (const [id, event] of [["observe-scope", "change"], ["observe-management-group", "input"], ["observe-reader-group", "change"], ["observe-reader-group-id", "input"], ["observe-resource-groups", "input"]]) {
    $(id)?.addEventListener(event, observeEdited, listenerOpts);
  }
  $("observe-target-filter")?.addEventListener("input", renderObserveTargets, listenerOpts);
  $("observe-search-again")?.addEventListener("click", () => {
    if (observeOptions.state !== "searching") { readObserveOptions(true); syncObserveUi(); }
  }, listenerOpts);
  $("observe-target-list")?.addEventListener("change", event => {
    const target = event.target?.dataset?.observeTarget;
    if (target) toggleObserveTarget(target, event.target.checked);
  }, listenerOpts);
  $("observe-target-list")?.addEventListener("click", event => {
    const id = event.target?.closest?.("[data-observe-open]")?.dataset.observeOpen;
    if (!id) return;
    if (event.target.closest("[aria-expanded]").getAttribute("aria-expanded") === "true") observeOpen.delete(id); else observeOpen.add(id);
    renderObserveTargets();
  }, listenerOpts);
  $("ai-model")?.addEventListener("change", () => { aiModelTouched = true; renderTelemetryAndArch(); controls(); }, listenerOpts);
  if ($("stencil-profile-file")) {
    $("stencil-profile-file").addEventListener("change", async (ev) => {
      const file = ev.target?.files?.[0], stEl = $("stencil-file-status");
      if (!file) { loadedStencilProfileJson = null; if (stEl) stEl.textContent = ""; return; }
      if (file.size > 262144) { loadedStencilProfileJson = null; if (stEl) stEl.textContent = "File exceeds 256 KiB limit"; return; }
      try {
        const raw = await file.text(), parsed = JSON.parse(raw);
        const sid = parsed?.stencil_id || parsed?.stencil?.stencil_id || parsed?.profile?.stencil_id || "";
        loadedStencilProfileJson = raw;
        if (stEl) stEl.textContent = sid ? `Loaded: ${sid}` : "Loaded JSON";
      } catch { loadedStencilProfileJson = null; if (stEl) stEl.textContent = "Invalid JSON"; }
    });
  }
  if ($("refresh-preflight")) $("refresh-preflight").addEventListener("click", () => refreshPreflightAndLogs(true));
  if ($("log-level-filter")) $("log-level-filter").addEventListener("change", () => refreshLogs(true));
  if ($("live-console-body")) {
    $("live-console-body").addEventListener("scroll", () => {
      const body = $("live-console-body");
      logFollowed = body.scrollHeight - body.scrollTop - body.clientHeight < 40;
      if (logFollowed) $("live-console-follow").hidden = true;
    }, { passive: true });
    if (typeof ResizeObserver === "function") {
      logResizeObserver = new ResizeObserver(keepLogEndInView);
      logResizeObserver.observe($("live-console-body"));
    }
    $("live-console-follow").addEventListener("click", () => {
      logFollowed = true;
      keepLogEndInView();
      $("live-console-follow").hidden = true;
      $("live-console-body").focus({ preventScroll: true });
    });
  }
  if ($("copy-diagnostics")) {
    $("copy-diagnostics").addEventListener("click", async () => {
      try {
        const lvl = $("log-level-filter")?.value || "all";
        const bundle = await request(`support-log?level=${encodeURIComponent(lvl)}`);
        lastSupportLogPayload = bundle;
        copyWithFeedback("copy-diagnostics", JSON.stringify(bundle.structured || bundle, null, 2), "copiedDiagnostics", "copyDiagnostics");
      } catch {
        copyWithFeedback("copy-diagnostics", JSON.stringify({
          exported_at: new Date().toISOString(), phase: status?.phase || "unknown",
          logs: lastLogs.slice(-60),
        }, null, 2), "copiedDiagnostics", "copyDiagnostics");
      }
    });
  }
  if ($("show-rollback-plan")) {
    $("show-rollback-plan").addEventListener("click", async () => {
      const drawer = $("rollback-plan-drawer");
      if (!drawer) return;
      if (!drawer.hidden) { drawer.hidden = true; return; }
      try {
        const plan = await request("rollback-plan");
        const ol = $("rollback-steps");
        if (ol && Array.isArray(plan.steps)) {
          ol.replaceChildren(...plan.steps.map(s => {
            const li = document.createElement("li");
            const strong = document.createElement("strong");
            strong.textContent = (locale === "ko" && s.title_ko) ? s.title_ko : s.title;
            const code = document.createElement("code");
            code.textContent = s.command;
            li.append(strong, code);
            return li;
          }));
        }
        drawer.hidden = false;
      } catch (err) {
        notice("requestFailed", err instanceof Error ? err.message : "");
      }
    });
  }
  const onClick = (id, run) => $(id).addEventListener("click", run, listenerOpts);
  onClick("abort-bootstrap", () => {
    if (runKind() !== "running") return;
    $("abort-confirm-panel").hidden = false;
    $("abort-bootstrap").hidden = true;
    $("abort-ask-title").focus();
  });
  const keepRunning = () => { closeAbortPanel(); $("abort-bootstrap").focus(); };
  onClick("abort-confirm-cancel", keepRunning);
  onClick("abort-confirm-submit", async () => {
    closeAbortPanel();
    await mutate("abort", { confirmation: "ABORT" });
    refreshPreflightAndLogs(true);
  });
  function closeKillOrphanPanel() {
    if ($("kill-orphan-confirm-panel")) $("kill-orphan-confirm-panel").hidden = true;
    if ($("kill-orphan-confirm-input")) $("kill-orphan-confirm-input").value = "";
    if ($("kill-orphan-confirm-submit")) $("kill-orphan-confirm-submit").disabled = true;
  }
  if ($("kill-orphan")) {
    $("kill-orphan").addEventListener("click", () => {
      if (!orphanDeploymentState(status).canKill) return;
      const panel = $("kill-orphan-confirm-panel");
      if (panel) panel.hidden = false;
      if ($("kill-orphan-confirm-input")) { $("kill-orphan-confirm-input").value = ""; $("kill-orphan-confirm-input").focus(); }
      if ($("kill-orphan-confirm-submit")) $("kill-orphan-confirm-submit").disabled = true;
    });
  }
  if ($("kill-orphan-confirm-input")) {
    $("kill-orphan-confirm-input").addEventListener("input", () => {
      if ($("kill-orphan-confirm-submit")) {
        $("kill-orphan-confirm-submit").disabled = $("kill-orphan-confirm-input").value.trim() !== "STOP";
      }
    });
  }
  if ($("kill-orphan-confirm-cancel")) {
    $("kill-orphan-confirm-cancel").addEventListener("click", closeKillOrphanPanel);
  }
  if ($("kill-orphan-confirm-submit")) {
    $("kill-orphan-confirm-submit").addEventListener("click", async () => {
      if ($("kill-orphan-confirm-input")?.value.trim() !== "STOP") return;
      if (!orphanDeploymentState(status).canKill) return;
      closeKillOrphanPanel();
      await action("kill_orphan");
      refreshPreflightAndLogs(true);
    });
  }
  document.addEventListener("keydown", (ev) => {
    if (ev.key === "Escape") {
      let handled = false;
      const kp = $("kill-orphan-confirm-panel");
      if (kp && !kp.hidden) { closeKillOrphanPanel(); handled = true; }
      if (!$("abort-confirm-panel").hidden) { keepRunning(); handled = true; }
      const rb = $("rollback-plan-drawer");
      if (rb && !rb.hidden) { rb.hidden = true; handled = true; }
      const pd = $("perm-drawer");
      if (pd && !pd.hidden) {
        pd.hidden = true;
        const btn = $("toggle-perm-btn");
        if (btn) {
          btn.setAttribute("aria-expanded", "false");
          btn.dataset.i18n = "showPermDetails";
          btn.textContent = text("showPermDetails");
        }
        handled = true;
      }
      const ap = $("abort-confirm-panel");
      if (ap && !ap.hidden) { closeAbortPanel(); handled = true; }
      if (handled && embedded) {
        if (root instanceof HTMLElement) root.dataset.fdaiEscConsumedAt = String(Date.now());
        ev.preventDefault();
        ev.stopPropagation();
      }
    }
  }, listenerOpts);

  if (embedded && onNavigate) {
    qsa('a[href^="/"]').forEach(link => {
      link.addEventListener("click", (ev) => {
        if (ev.metaKey || ev.ctrlKey || ev.shiftKey || ev.altKey || ev.button !== 0) return;
        const href = link.getAttribute("href");
        if (!href || href.startsWith("/setup")) return;
        ev.preventDefault();
        onNavigate(href);
      }, listenerOpts);
    });
  }

  qsa(".step-trigger[data-target-step]").forEach(btn => {
    btn.addEventListener("click", () => {
      const target = Number(btn.getAttribute("data-target-step"));
      if (target >= 1 && target <= 4) navigateToStep(target);
    }, listenerOpts);
  });
  if ($("wizard-prev-btn")) $("wizard-prev-btn").addEventListener("click", () => { if (activeStep > 1) navigateToStep(activeStep - 1); }, listenerOpts);
  if ($("wizard-next-btn")) $("wizard-next-btn").addEventListener("click", () => {
    if (status?.phase === "working" && activeStep < 3) {
      navigateToStep(3);
      return;
    }
    if (activeStep < 4) navigateToStep(activeStep + 1);
  }, listenerOpts);
  if ($("resource-group")) {
    $("resource-group").addEventListener("focus", () => {
      rgInputFocused = true;
    }, listenerOpts);
    $("resource-group").addEventListener("input", () => {
      const rt = qs('input[name="runtime-platform"]:checked')?.value || "container-apps";
      const reg = resolveActiveRegion();
      const autoDef = $("resource-group").placeholder || computeDefaultResourceGroup(rt, reg);
      const val = $("resource-group").value.trim();
      if (val && val !== autoDef) {
        rgManuallyEdited = true;
        rgResetToAuto = false;
      } else {
        rgManuallyEdited = false;
        rgResetToAuto = true;
      }
      renderTelemetryAndArch();
      controls();
    }, listenerOpts);
    $("resource-group").addEventListener("blur", () => {
      rgInputFocused = false;
      const input = $("resource-group");
      if (input && !input.value.trim()) {
        rgManuallyEdited = false;
        rgResetToAuto = true;
        delete namingOverrides.resource_group;
      }
      renderTelemetryAndArch();
      controls();
    }, listenerOpts);
  }
  if ($("rg-reset-btn")) {
    $("rg-reset-btn").addEventListener("click", () => {
      rgManuallyEdited = false;
      rgInputFocused = false;
      rgResetToAuto = true;
      delete namingOverrides.resource_group;
      renderTelemetryAndArch();
      controls();
    }, listenerOpts);
  }
  if ($("vnet-name")) {
    $("vnet-name").addEventListener("focus", () => { vnetInputFocused = true; }, listenerOpts);
    $("vnet-name").addEventListener("input", () => {
      const rt = qs('input[name="runtime-platform"]:checked')?.value || "container-apps";
      const reg = resolveActiveRegion();
      const val = $("vnet-name").value.trim();
      const autoDef = $("vnet-name").placeholder || computeDefaultVnetName(rt, reg);
      if (val && val !== autoDef) {
        vnetManuallyEdited = true;
        vnetResetToAuto = false;
      } else {
        vnetManuallyEdited = false;
        vnetResetToAuto = true;
      }
      renderTelemetryAndArch();
      controls();
    }, listenerOpts);
    $("vnet-name").addEventListener("blur", () => {
      vnetInputFocused = false;
      const input = $("vnet-name");
      if (input && !input.value.trim()) {
        vnetManuallyEdited = false;
        vnetResetToAuto = true;
        delete namingOverrides.vnet;
      }
      renderTelemetryAndArch();
      controls();
    }, listenerOpts);
  }
  if ($("vnet-reset-btn")) {
    $("vnet-reset-btn").addEventListener("click", () => {
      vnetManuallyEdited = false;
      vnetInputFocused = false;
      vnetCidrManuallyEdited = false;
      vnetCidrInputFocused = false;
      vnetResetToAuto = true;
      if ($("vnet-cidr")) $("vnet-cidr").value = "";
      delete namingOverrides.vnet;
      renderTelemetryAndArch();
      controls();
    }, listenerOpts);
  }
  if ($("vnet-cidr")) {
    $("vnet-cidr").addEventListener("focus", () => { vnetCidrInputFocused = true; }, listenerOpts);
    $("vnet-cidr").addEventListener("input", () => {
      vnetCidrManuallyEdited = true;
      vnetResetToAuto = false;
      renderTelemetryAndArch();
      controls();
    }, listenerOpts);
    $("vnet-cidr").addEventListener("blur", () => {
      vnetCidrInputFocused = false;
      renderTelemetryAndArch();
      controls();
    }, listenerOpts);
  }
  qsa('input[name="network-access-mode"]').forEach(el => {
    el.addEventListener("change", () => {
      networkModeTouched = true;
      syncNetworkAccessUi();
      renderTelemetryAndArch();
      controls();
    }, listenerOpts);
  });
  if ($("private-dns-mode")) {
    $("private-dns-mode").addEventListener("change", () => {
      networkModeTouched = true;
      syncNetworkAccessUi();
      renderTelemetryAndArch();
      controls();
    }, listenerOpts);
  }
  if ($("private-dns-rg")) {
    $("private-dns-rg").addEventListener("input", () => {
      networkModeTouched = true;
      syncNetworkAccessUi();
      renderTelemetryAndArch();
      controls();
    }, listenerOpts);
  }
  if ($("console-owner-id")) {
    $("console-owner-id").addEventListener("input", () => { consoleOwnerEdited = true; syncConsoleOwner(); }, listenerOpts);
    $("console-owner-id").addEventListener("change", () => { checkConsoleOwner(); }, listenerOpts);
  }
  $("install-reason").addEventListener("click", () => {
    focusEgressProblem(egressInputError(getSelectedNetworkMode(), getEgressInputs()));
  }, listenerOpts);
  if ($("egress-mode")) $("egress-mode").addEventListener("change", () => { preselectHub(); egressEdited(); }, listenerOpts);
  for (const [id, part] of [["hub-vnet-id", "vnet"], ["egress-next-hop-ip", "hop"]]) {
    if ($(id)) $(id).addEventListener("input", () => { hubManual[part] = true; egressEdited(); }, listenerOpts);
  }
  for (const id of ["hub-peering-name", "fdai-peering-name"]) {
    if (!$(id)) continue;
    $(id).addEventListener("input", egressEdited, listenerOpts);
    // An emptied field gets its automatic name back.
    $(id).addEventListener("blur", syncNetworkAccessUi, listenerOpts);
  }
  if ($("hub-vnet-picker")) {
    $("hub-vnet-picker").addEventListener("change", () => {
      const chosen = $("hub-vnet-picker").value;
      hubManual.vnet = chosen === HUB_MANUAL;
      if (!hubManual.vnet && !sameText(chosen, $("hub-vnet-id").value.trim())) {
        $("hub-vnet-id").value = chosen;
        hubManual.hop = false;
        // The old next hop belongs to the old VNet.
        const hopInput = $("egress-next-hop-ip");
        const hub = selectedHub();
        if (!hub?.next_hops.some(h => h.ip === hopInput.value.trim())) hopInput.value = onlyNextHop(hub);
      }
      egressEdited();
    }, listenerOpts);
    $("next-hop-picker").addEventListener("change", () => {
      const chosen = $("next-hop-picker").value;
      hubManual.hop = chosen === HUB_MANUAL;
      if (!hubManual.hop) $("egress-next-hop-ip").value = chosen;
      egressEdited();
    }, listenerOpts);
    $("peering-picker").addEventListener("change", () => choosePeering($("peering-picker").value), listenerOpts);
    $("app-subnet-picker").addEventListener("change", () => chooseSubnet(appSubnetKey(), $("app-subnet-picker").value), listenerOpts);
    $("endpoint-subnet-picker").addEventListener("change", () => chooseSubnet("subnet_pe", $("endpoint-subnet-picker").value), listenerOpts);
    $("hub-search-again").addEventListener("click", () => { vnetSubnets.id = "-"; searchHubNetworks(true); }, listenerOpts);
  }
  if ($("target-subscription")) {
    $("target-subscription").addEventListener("change", async () => {
      const chosen = $("target-subscription").value;
      if (!chosen || switchingSubscription || chosen === targetSubscription()?.id) return;
      // Names, permissions and the hub check depend on the subscription, so the server needs it now.
      switchingSubscription = chosen;
      lastPreflight = null;
      syncTargetSubscriptionSelect();
      syncNetworkCheckUi();
      try {
        await action("configure", { subscription_id: chosen });
      } finally {
        switchingSubscription = "";
        renderTelemetryAndArch();
        controls();
        $("target-subscription").focus();
      }
    }, listenerOpts);
  }
  if ($("check-network")) {
    $("check-network").addEventListener("click", async () => {
      if (checkingNetwork) return;
      // The check reads the resource group and VNet of this target, so it needs the names from step 2 too.
      const runtimePlatform = qs('input[name="runtime-platform"]:checked')?.value || "container-apps";
      const patch = {
        runtime_platform: runtimePlatform,
        ...getTargetNameInputs(runtimePlatform),
        vnet_name: submittedVnetName(),
        vnet_cidr: ($("vnet-cidr")?.value || "").trim(),
        network_access_mode: getSelectedNetworkMode(),
        ...getEgressInputs(),
      };
      checkingNetwork = true;
      networkCheckRun = { startedAt: Date.now(), commands: [], checks: [] };
      $("network-check-commands").open = true;
      syncNetworkCheckUi();
      try {
        await action("configure", patch);
        if (sameEgressAsServer()) {
          watchNetworkCheck();
          await refreshPreflightAndLogs("network");
        }
      } finally {
        checkingNetwork = false;
        $("network-check-commands").open = false;
        syncNetworkCheckUi();
      }
      refreshPreflightAndLogs();
      readNetworkCheckRun();
    }, listenerOpts);
  }
  onClick("network-test-run", () => launch("test"));
  onClick("deploy-test-first", () => launch("test"));
  onClick("deploy-open", () => launch("deploy"));
  onClick("dryrun-start", () => launch("dry-run"));
  onClick("network-test-dismiss", () => closeLaunchAsk("network-test-run"));
  onClick("deploy-dismiss", () => closeLaunchAsk("deploy-open"));
  onClick("network-test-approve", () => {
    const reviewId = networkAfterFailure() ? status.execution.review_id : reviewCurrent() && status.review.id;
    if (!reviewId) return;
    launchAsk = "";
    action("prepare_network", { review_id: reviewId, confirm_create_resources: true, firewall_features: featuresOf(launchPlan) });
  });
  onClick("network-test-stop", () => action("cancel"));
  onClick("replan", async () => { if (await replan("replan")) $("review-heading").focus(); });
  for (const id of ["expired-edit", "launch-edit", "network-test-edit", "prereq-edit", "recovery-edit"]) onClick(id, () => navigateToStep(2));
  onClick("copy-network-handoff", () => copyWithFeedback("copy-network-handoff", $("network-test-handoff-code").textContent));
  onClick("network-copy-evidence", () => copyWithFeedback("network-copy-evidence", $("network-test-evidence-text").textContent, "copiedCmd"));
  onClick("network-copy-blocked", () => copyWithFeedback("network-copy-blocked", blockedHosts(networkTestView(status.network_test).checks).join("\n"), "copiedCmd"));
  for (const id of ["network-copy-firewall", "document-copy-request"]) onClick(id, () => copyWithFeedback(id, firewallRequest(), "copiedCmd"));
  onClick("document-download", downloadInstallDocument);
  onClick("network-download-xlsx", () => qs('#review-whitelist-card [data-wl-action="download-xlsx"]')?.click());
  if ($("console-allowed-cidrs")) {
    $("console-allowed-cidrs").addEventListener("input", () => {
      networkModeTouched = true;
      preservedConsoleAllowedCidrs = ($("console-allowed-cidrs")?.value || "").trim();
      syncNetworkAccessUi();
      renderTelemetryAndArch();
      controls();
    }, listenerOpts);
  }
  if ($("hub-app-name")) {
    $("hub-app-name").addEventListener("input", () => {
      renderTelemetryAndArch();
    }, listenerOpts);
  }
  if ($("open-naming-details-btn")) {
    $("open-naming-details-btn").addEventListener("click", () => {
      const disc = $("naming-disclosure");
      if (disc) {
        disc.open = !disc.open;
        if (disc.open) disc.scrollIntoView({ behavior: "smooth", block: "nearest" });
      }
    }, listenerOpts);
  }
  if ($("open-naming-abbr-btn")) {
    $("open-naming-abbr-btn").addEventListener("click", () => {
      for (const id of ["naming-disclosure", "naming-typecodes-disclosure"]) if ($(id)) $(id).open = true;
      $("naming-typecodes-disclosure")?.scrollIntoView({ behavior: "smooth", block: "nearest" });
    }, listenerOpts);
  }
  // The values of the custom rules, kept while another preset is selected.
  let namingDraft = null;
  let namingTemplatesDraft = null;
  const NAMING_RULE_IDS = [
    "naming-org", "naming-system", "naming-system-short", "naming-env", "naming-workload", "naming-mgmt",
    "naming-zone", "naming-prefix", "naming-postfix", "naming-delimiter",
  ];
  const readInputs = attr => Object.fromEntries([...qsa(`input[${attr}]`)].map(el => [el.getAttribute(attr), el.value]));
  const writeInputs = (attr, values) => qsa(`input[${attr}]`).forEach(el => { el.value = values[el.getAttribute(attr)] ?? el.value; });
  function keepNamingTemplates() {
    const templates = readInputs("data-tpl");
    if (Object.values(templates).some(v => v.trim())) namingTemplatesDraft = templates;
  }
  function keepNamingDraft() {
    if (namingPresetState === "caf") return;
    keepNamingTemplates();
    namingDraft = {
      preset: namingPresetState,
      rules: Object.fromEntries(NAMING_RULE_IDS.map(id => [id, $(id)?.value || ""])),
      typeCodes: readInputs("data-tc"),
      overrides: { ...namingOverrides },
      resourceGroup: rgManuallyEdited ? $("resource-group").value : "",
      vnetName: vnetManuallyEdited ? $("vnet-name").value : "",
    };
  }
  function restoreNamingDraft() {
    if (namingPresetState !== "caf" || !namingDraft) return;
    for (const id of NAMING_RULE_IDS) if ($(id)) $(id).value = namingDraft.rules[id];
    writeInputs("data-tc", namingDraft.typeCodes);
    // A name that was edited in the meantime stays.
    Object.assign(namingOverrides, { ...namingDraft.overrides, ...namingOverrides });
    if (namingDraft.resourceGroup && !rgManuallyEdited) {
      $("resource-group").value = namingDraft.resourceGroup;
      rgManuallyEdited = true;
      rgResetToAuto = false;
    }
    if (namingDraft.vnetName && !vnetManuallyEdited) {
      $("vnet-name").value = namingDraft.vnetName;
      vnetManuallyEdited = true;
      vnetResetToAuto = false;
    }
  }
  function applyNamingPreset(preset) {
    namingTouched = true;
    if (preset === "caf") keepNamingDraft();
    else restoreNamingDraft();
    namingPresetState = preset;
    if (preset === "caf") {
      const rCaf = qs('input[name="naming-mode"][value="caf"]');
      if (rCaf) rCaf.checked = true;
      for (const id of ["naming-org", "naming-system-short", "naming-env", "naming-workload", "naming-mgmt", "naming-zone", "naming-prefix", "naming-postfix"]) {
        if ($(id)) $(id).value = "";
      }
      if ($("naming-system")) $("naming-system").value = "fdai";
      if ($("naming-delimiter")) $("naming-delimiter").value = "-";
      qsa("input[data-tpl]").forEach(el => { el.value = ""; });
      qsa("input[data-tc]").forEach(el => {
        const k = el.getAttribute("data-tc");
        if (k && DEFAULT_TYPE_CODES[k]) el.value = DEFAULT_TYPE_CODES[k];
      });
      for (const k of Object.keys(namingOverrides)) delete namingOverrides[k];
      rgManuallyEdited = false;
      vnetManuallyEdited = false;
    } else if (preset === "org") {
      const rCust = qs('input[name="naming-mode"][value="custom"]');
      if (rCust) rCust.checked = true;
      keepNamingTemplates();
      qsa("input[data-tpl]").forEach(el => { el.value = ""; });
      if ($("naming-org") && !$("naming-org").value.trim()) $("naming-org").focus();
    } else if (preset === "template") {
      const rCust = qs('input[name="naming-mode"][value="custom"]');
      if (rCust) rCust.checked = true;
      if ($("naming-disclosure")) $("naming-disclosure").open = true;
      if ($("naming-templates-disclosure")) {
        $("naming-templates-disclosure").hidden = false;
        $("naming-templates-disclosure").open = true;
      }
      if (namingTemplatesDraft && !Object.values(readInputs("data-tpl")).some(v => v.trim())) writeInputs("data-tpl", namingTemplatesDraft);
      if ($("tpl-default") && !$("tpl-default").value.trim()) {
        $("tpl-default").value = "{org}-{system}-{type}-{role}-{env}-{mgmt}-{zone}";
      }
      if ($("tpl-subnet") && !$("tpl-subnet").value.trim()) {
        $("tpl-subnet").value = "{org}-{system}-{type}-{role}-{zone}";
      }
      if ($("tpl-alphanumeric") && !$("tpl-alphanumeric").value.trim()) {
        $("tpl-alphanumeric").value = "{org}{system}{type}";
      }
      if ($("tpl-default")) $("tpl-default").focus();
    }
    renderTelemetryAndArch();
    controls();
  }
  qsa("button[data-naming-preset]").forEach(btn => {
    btn.addEventListener("click", () => applyNamingPreset(btn.getAttribute("data-naming-preset") || "caf"), listenerOpts);
  });
  qsa("input[data-tpl]").forEach(el => {
    el.addEventListener("focus", () => { lastFocusedTemplateInput = el; }, listenerOpts);
  });
  qsa("button[data-insert-token]").forEach(btn => {
    btn.addEventListener("click", () => {
      const tok = btn.getAttribute("data-insert-token") || "";
      const target = lastFocusedTemplateInput || $("tpl-default");
      if (!target || !tok) return;
      const start = typeof target.selectionStart === "number" ? target.selectionStart : target.value.length;
      const end = typeof target.selectionEnd === "number" ? target.selectionEnd : target.value.length;
      const before = target.value.slice(0, start);
      const after = target.value.slice(end);
      const sep = before && !before.endsWith("-") && !before.endsWith("_") && target.id !== "tpl-alphanumeric" ? "-" : "";
      target.value = `${before}${sep}${tok}${after}`;
      target.focus();
      namingTouched = true;
      const rCust = qs('input[name="naming-mode"][value="custom"]');
      if (rCust) rCust.checked = true;
      namingPresetState = "template";
      renderTelemetryAndArch();
      controls();
    }, listenerOpts);
  });
  qsa('#naming-org, #naming-system, #naming-system-short, #naming-env, #naming-workload, #naming-mgmt, #naming-zone, #naming-prefix, #naming-postfix, input[data-tc], input[data-tpl]').forEach(el => {
    el.addEventListener("input", () => {
      namingTouched = true;
      const hasAnyCustom = Boolean(
        ($("naming-org")?.value || "").trim() ||
        !["", "fdai"].includes(($("naming-system")?.value || "").trim().toLowerCase()) ||
        ($("naming-env")?.value || "").trim() ||
        ($("naming-system-short")?.value || "").trim() ||
        ($("naming-workload")?.value || "").trim() ||
        ($("naming-mgmt")?.value || "").trim() ||
        ($("naming-zone")?.value || "").trim() ||
        ($("naming-prefix")?.value || "").trim() ||
        ($("naming-postfix")?.value || "").trim() ||
        Array.from(qsa("input[data-tpl]")).some(i => i.value.trim()) ||
        Object.keys(readNamingConfigFromUi().type_codes).length
      );
      if (hasAnyCustom) {
        const rCust = qs('input[name="naming-mode"][value="custom"]');
        if (rCust) rCust.checked = true;
        if (el.hasAttribute("data-tpl")) namingPresetState = "template";
      } else if (namingPresetState !== "template") {
        const rCaf = qs('input[name="naming-mode"][value="caf"]');
        if (rCaf) rCaf.checked = true;
        namingPresetState = "caf";
      }
      syncResourceTags();
      renderTelemetryAndArch();
      controls();
    }, listenerOpts);
  });
  qsa('input[name="naming-mode"], #naming-delimiter').forEach(el => {
    el.addEventListener("change", () => {
      namingTouched = true;
      if (el.name === "naming-mode") {
        applyNamingPreset(el.value !== "custom" ? "caf" : namingDraft?.preset || "org");
        return;
      }
      renderTelemetryAndArch();
      controls();
    }, listenerOpts);
  });
  if ($("naming-reset-overrides")) {
    $("naming-reset-overrides").addEventListener("click", () => {
      for (const k of Object.keys(namingOverrides)) delete namingOverrides[k];
      rgManuallyEdited = false;
      vnetManuallyEdited = false;
      renderTelemetryAndArch();
      controls();
    }, listenerOpts);
  }
  onClick("global-names-edit", () => { const row = globalNames.rows.find(isBlockedName); if (row) focusBlockedName(row); });
  onClick("names-forget", async () => {
    applyNamingPreset("caf");
    namingDraft = namingTemplatesDraft = null;
    regionManuallyEdited = false;
    // Typed or reset names of FDAI are forgotten too, not only the ones that the Hub saved.
    delete targetNameDrafts.console;
    rgResetToAuto = vnetResetToAuto = false;
    await action("forget_names");
    $("naming-org")?.focus();
  });
  if ($("naming-export-btn")) {
    $("naming-export-btn").addEventListener("click", () => {
      const cfg = readNamingConfigFromUi();
      const blob = new Blob([JSON.stringify(cfg, null, 2)], { type: "application/json" });
      const url = URL.createObjectURL(blob);
      const a = document.createElement("a");
      a.href = url;
      a.download = `fdai-naming-profile${cfg.org_code ? `-${cfg.org_code}` : ""}.json`;
      document.body.appendChild(a);
      a.click();
      a.remove();
      URL.revokeObjectURL(url);
    }, listenerOpts);
  }
  if ($("naming-import-btn") && $("naming-import-file")) {
    $("naming-import-btn").addEventListener("click", () => $("naming-import-file").click(), listenerOpts);
    $("naming-import-file").addEventListener("change", async () => {
      const file = $("naming-import-file").files?.[0];
      if (!file) return;
      try {
        const raw = await file.text();
        if (raw.length > 65536) return;
        const parsed = JSON.parse(raw);
        if (!parsed || typeof parsed !== "object") return;
        namingTouched = true;
        const rMode = qs(`input[name="naming-mode"][value="${parsed.mode === "custom" ? "custom" : "caf"}"]`);
        if (rMode) rMode.checked = true;
        if ($("naming-org")) $("naming-org").value = String(parsed.org_code || "");
        if ($("naming-system")) $("naming-system").value = String(parsed.system_code || "fdai");
        if ($("naming-system-short")) $("naming-system-short").value = String(parsed.system_short || "");
        if ($("naming-env")) $("naming-env").value = String(parsed.env_code || "");
        if ($("naming-workload")) $("naming-workload").value = String(parsed.workload_code || "");
        if ($("naming-mgmt")) $("naming-mgmt").value = String(parsed.mgmt_code || "");
        if ($("naming-zone")) $("naming-zone").value = String(parsed.zone_code || "");
        if ($("naming-prefix")) $("naming-prefix").value = String(parsed.prefix || "");
        if ($("naming-postfix")) $("naming-postfix").value = String(parsed.postfix || "");
        if ($("naming-delimiter")) $("naming-delimiter").value = typeof parsed.delimiter === "string" ? parsed.delimiter : "-";
        qsa("input[data-tc]").forEach(el => {
          const k = el.getAttribute("data-tc");
          if (k) el.value = (parsed.type_codes && parsed.type_codes[k]) || DEFAULT_TYPE_CODES[k] || "";
        });
        qsa("input[data-tpl]").forEach(el => {
          const k = el.getAttribute("data-tpl");
          if (k) el.value = (parsed.templates && parsed.templates[k]) || "";
        });
        for (const k of Object.keys(namingOverrides)) delete namingOverrides[k];
        if (parsed.overrides && typeof parsed.overrides === "object") {
          for (const [k, v] of Object.entries(parsed.overrides)) {
            if (v) namingOverrides[k] = String(v);
          }
        }
        rgManuallyEdited = false;
        vnetManuallyEdited = false;
        namingDraft = namingTemplatesDraft = null;
        renderTelemetryAndArch();
        controls();
      } catch {
        notice("invalid");
      } finally {
        $("naming-import-file").value = "";
      }
    }, listenerOpts);
  }

  // A collapsed section can hold the field, and a hidden field cannot take the focus.
  function focusEgressProblem(egressErr) {
    const [input, picker] = /HubVnet/.test(egressErr) ? ["hub-vnet-id", "hub-vnet-picker"]
      : /NextHop/.test(egressErr) ? ["egress-next-hop-ip", "next-hop-picker"]
      : egressErr === "invalidPeeringName" ? (isPeeringName(getEgressInputs().fdai_peering_name) ? ["hub-peering-name"] : ["fdai-peering-name"])
      : ["egress-mode", "egress-mode"];
    focusField($(input)?.closest("[hidden]") ? picker : input);
  }
  function focusField(id) {
    const field = $(id);
    for (let box = field?.closest("details"); box; box = box.parentElement?.closest("details")) box.open = true;
    field?.focus();
  }
  // Optional settings stay closed. They open once when a value inside becomes invalid or a policy needs tags.
  function syncOptionalFields() {
    const box = $("optional-fields-disclosure");
    if (!box) return;
    const shown = el => el && !el.closest("[hidden]");
    const attention = [...box.querySelectorAll('[aria-invalid="true"], .field-error')].some(shown) ||
      shown($("resource-tags-policy-hint"));
    if (attention && box.dataset.attention !== "true") box.open = true;
    box.dataset.attention = String(Boolean(attention));
    const custom = [
      userPickedReleaseVersion && $("release-version-select")?.value ? "release-version-field" : "",
      $("resource-tags") && $("resource-tags").value.trim() !== $("resource-tags").defaultValue.trim() ? "resource-tags-field" : "",
      $("console-entra-app-id")?.value.trim() ? "console-entra-app-id-field" : "",
    ].filter(id => id && !$(id)?.hidden).length;
    setText("optional-fields-pill", attention ? text("optionalFieldsCheck")
      : custom === 0 ? text("optionalFieldsDefault")
      : locale === "ko" ? `${custom}개 변경됨` : `${custom} changed`);
    $("optional-fields-pill").dataset.status = attention ? "warn" : "";
  }
  /** Region, naming and resource group as entered in step 2. Values that follow the defaults are left out. */
  function getTargetNameInputs(runtimePlatform) {
    const inputs = {};
    const region = resolveActiveRegion();
    const target = getSelectedInstallTarget();
    const naming = readNamingConfigFromUi();
    const resourceGroup = ($("resource-group")?.value || "").trim();
    const autoResourceGroup = computeDefaultResourceGroup(runtimePlatform, region);
    if (region) inputs.region = region;
    if (status?.guided_profile?.install_target && target !== status.guided_profile.install_target) inputs.install_target = target;
    if (target === "lifecycle-hub") {
      // The naming rules of this page belong to FDAI.
    } else if (namingTouched || naming.mode === "custom" || Object.keys(naming.overrides).length > 0 || Object.keys(naming.templates).length > 0) {
      inputs.naming = naming;
    }
    if (rgResetToAuto || (status?.guided_profile?.resource_group_mode === "custom" && (!resourceGroup || resourceGroup === autoResourceGroup))) {
      inputs.resource_group = "";
    } else if (rgManuallyEdited && resourceGroup && resourceGroup !== autoResourceGroup) {
      inputs.resource_group = resourceGroup;
    }
    return inputs;
  }
  // Azure can take some seconds to answer. Step 2 waits for it, so that nothing changes below the plan.
  let planning = false;
  async function whilePlanning(answer) {
    planning = true;
    controls();
    try {
      return await answer;
    } finally {
      planning = false;
      controls();
    }
  }
  async function submitTargetPlan() {
    if (planning) return;
    const installTarget = getSelectedInstallTarget();
    const isHubTarget = installTarget === "lifecycle-hub";
    const runtimePlatform = isHubTarget ? "container-apps" : (qs('input[name="runtime-platform"]:checked')?.value || "container-apps");
    const dbMode = qs('input[name="database-mode"]:checked')?.value || defaultDbModeForRuntime(runtimePlatform);
    const edition = $("edition-select")?.value || "lite-observe-alert";
    const subscriptionId = targetSubscription()?.id;
    if (typeof subscriptionId !== "string") return notice("signInFirst");
    const regionVal = resolveActiveRegion();
    const rgInputVal = $("resource-group") ? $("resource-group").value.trim() : "";
    if (!isValidResourceGroup(rgInputVal)) {
      if ($("rg-error")) {
        $("rg-error").hidden = false;
        $("rg-error").textContent = text("invalidResourceGroup");
      }
      focusField("resource-group");
      return;
    }
    const tagsInputVal = $("resource-tags") ? $("resource-tags").value.trim() : "";
    if (!isValidResourceTagsClient(tagsInputVal, false)) {
      if ($("resource-tags-error")) {
        $("resource-tags-error").hidden = false;
        $("resource-tags-error").textContent = text("invalidResourceTags");
      }
      focusField("resource-tags");
      return;
    }
    if ($("resource-tags-error")) $("resource-tags-error").hidden = true;
    const vnetNameVal = $("vnet-name") ? $("vnet-name").value.trim() : "";
    const vnetCidrVal = $("vnet-cidr") ? $("vnet-cidr").value.trim() : "";
    const vnetErr = $("vnet-error");
    const cidrError = vnetCidrErrorText(vnetCidrVal);
    const cidrOk = !cidrError;
    const nameOk = isValidVnetName(vnetNameVal);
    if (!cidrOk || !nameOk) {
      if (vnetErr) {
        vnetErr.hidden = false;
        vnetErr.textContent = cidrError || text("invalidVnetName");
      }
      if (!nameOk && $("vnet-name")) focusField("vnet-name");
      else focusField("vnet-cidr");
      return;
    }
    if (vnetErr) vnetErr.hidden = true;
    const autoDefaultRg = computeDefaultResourceGroup(runtimePlatform, regionVal);
    const submitVnetName = submittedVnetName();
    const networkAccessMode = getSelectedNetworkMode();
    const privateDnsMode = $("private-dns-mode")?.value || "auto";
    const privateDnsRg = ($("private-dns-rg")?.value || "").trim();
    const consoleAllowedCidrs = ($("console-allowed-cidrs")?.value || "").trim();
    const privateNetErr = $("private-net-error");
    if (networkAccessMode !== "public") {
      if (runtimePlatform === "aks" && vnetCidrVal) {
        const prefixLen = Number(vnetCidrVal.split("/")[1]);
        if (prefixLen > 24) {
          if (privateNetErr) { privateNetErr.hidden = false; privateNetErr.textContent = text("aksPrivateCidrTooSmall"); }
          focusField("vnet-cidr");
          return;
        }
      }
      if (privateDnsMode === "existing" && !isValidResourceGroup(privateDnsRg)) {
        if (privateNetErr) { privateNetErr.hidden = false; privateNetErr.textContent = text("invalidPrivateDnsRg"); }
        focusField("private-dns-rg");
        return;
      }
      const egressErr = egressInputError(networkAccessMode, getEgressInputs());
      if (egressErr) {
        if (privateNetErr) { privateNetErr.hidden = false; privateNetErr.textContent = text(egressErr); }
        focusEgressProblem(egressErr);
        return;
      }
      if (acceptsAllowedCidrs() && consoleAllowedCidrs && !isValidCidrListClient(consoleAllowedCidrs)) {
        if (privateNetErr) { privateNetErr.hidden = false; privateNetErr.textContent = text("invalidAllowedCidrs"); }
        focusField("console-allowed-cidrs");
        return;
      }
    }
    if (privateNetErr) privateNetErr.hidden = true;
    const commonNetworkPayload = {
      vnet_name: submitVnetName,
      vnet_cidr: vnetCidrVal,
      network_access_mode: networkAccessMode,
      private_dns_mode: privateDnsMode,
      private_dns_resource_group: privateDnsMode === "existing" ? privateDnsRg : "",
      console_allowed_cidrs: acceptsAllowedCidrs() ? consoleAllowedCidrs : "",
      ...getEgressInputs(),
    };
    if (isHubTarget) {
      const hubPayload = {
        install_target: "lifecycle-hub",
        runtime_platform: "container-apps",
        database_placement: dbMode === "managed" ? "postgres-flex" : "postgres-aca",
        subscription_id: subscriptionId,
        default_lang: locale,
        resource_tags: tagsInputVal,
        ...commonNetworkPayload,
      };
      if (regionVal) hubPayload.region = regionVal;
      if (rgResetToAuto || (status?.guided_profile?.resource_group_mode === "custom" && (!rgInputVal || rgInputVal === autoDefaultRg))) {
        hubPayload.resource_group = "";
      } else if (rgManuallyEdited && rgInputVal && rgInputVal !== autoDefaultRg) {
        hubPayload.resource_group = rgInputVal;
      }
      const appName = $("hub-app-name")?.value?.trim() || "";
      const hubImg = $("hub-image")?.value?.trim() || "";
      const hubTid = $("hub-entra-tenant-id")?.value?.trim() || "";
      const hubCid = $("hub-entra-client-id")?.value?.trim() || "";
      const hubOids = $("hub-entra-operator-ids")?.value?.trim() || "";
      hubPayload.hub_app_name = appName;
      if (hubImg) hubPayload.hub_image = hubImg;
      else if (status?.guided_profile?.hub_image) hubPayload.hub_image = "";
      if (hubTid) hubPayload.hub_entra_tenant_id = hubTid;
      else if (status?.guided_profile?.hub_entra?.tenant_id) hubPayload.hub_entra_tenant_id = "";
      if (hubCid) hubPayload.hub_entra_client_id = hubCid;
      else if (status?.guided_profile?.hub_entra?.client_id) hubPayload.hub_entra_client_id = "";
      if (hubOids) hubPayload.hub_entra_operator_ids = hubOids;
      else if (status?.guided_profile?.hub_entra?.operator_ids) hubPayload.hub_entra_operator_ids = "";
      return action("install", hubPayload);
    }
    const namingCfg = readNamingConfigFromUi();
    if (!isNamingValidNow()) {
      if ($("naming-error")) {
        $("naming-error").hidden = false;
        $("naming-error").textContent = text("invalidPlannedNames");
      }
      focusField("naming-disclosure");
      return;
    }
    // Read before the wait, so the plan holds one state of the page.
    const targetNames = getTargetNameInputs(runtimePlatform);
    const [blockedNames] = await whilePlanning(Promise.all([settleGlobalNames(), settleObserveOptions()]));
    if (blockedNames.length > 0) {
      focusBlockedName(blockedNames[0]);
      return;
    }
    const observeErr = syncObserveUi();
    if (observeErr) {
      focusField(/targets/.test(observeErr) ? "observe-target-filter" : /resource_groups/.test(observeErr) ? "observe-resource-groups" : /reader_group/.test(observeErr) ? "observe-reader-group-id" : "observe-management-group");
      return;
    }
    const consoleEntraAppId = ($("console-entra-app-id")?.value || "").trim();
    const consoleEntraErr = $("console-entra-app-id-error");
    if (!isValidConsoleEntraAppId(consoleEntraAppId)) {
      if (consoleEntraErr) {
        consoleEntraErr.textContent = text("invalidConsoleEntraAppId");
        consoleEntraErr.hidden = false;
      }
      focusField("console-entra-app-id");
      return;
    }
    if (consoleEntraErr) consoleEntraErr.hidden = true;
    const consoleOwnerId = consoleOwnerValue();
    if (consoleOwnerId && !(await whilePlanning(checkConsoleOwner()))) {
      focusField("console-owner-id");
      syncConsoleOwner();
      return;
    }
    const relChoice = getSelectedReleaseInfo();
    const payload = {
      runtime_platform: runtimePlatform,
      subscription_id: subscriptionId,
      edition,
      default_lang: locale,
      ...commonNetworkPayload,
      ...getObserveInputs(),
      ai_model: getAiModelInput(),
      console_entra_app_id: consoleEntraAppId || "",
      console_owner_id: consoleOwnerId || "",
      resource_tags: tagsInputVal,
    };
    if (status?.guided_profile?.install_target === "lifecycle-hub") {
      payload.install_target = "console";
    }
    if (relChoice.version) payload.release_version = relChoice.version;
    if (relChoice.channel) payload.release_channel = relChoice.channel;
    Object.assign(payload, targetNames);
    if (loadedStencilProfileJson) {
      payload.stencil_profile_json = loadedStencilProfileJson;
    } else if (status?.guided_profile?.stencil_profile_loaded && (status?.phase === "ready" || editionManuallyEdited)) {
      payload.stencil_profile_json = "";
    }
    if (dbMode === "self-hosted") {
      payload.database_placement = runtimePlatform === "container-apps" ? "postgres-aca" : "postgres-aks";
    } else {
      payload.database_placement = "postgres-flex";
    }
    action("install", payload);
  }
  $("install-form").addEventListener("submit", event => {
    event.preventDefault();
    submitTargetPlan();
  });
  root.querySelectorAll('input[name="install-target"]').forEach(el => {
    el.addEventListener("change", () => {
      installTargetManuallyEdited = true;
      // Each target keeps the names that were entered for it.
      targetNameDrafts[getSelectedInstallTarget() === "lifecycle-hub" ? "console" : "lifecycle-hub"] = {
        group: rgManuallyEdited ? $("resource-group").value : "", vnet: vnetManuallyEdited ? $("vnet-name").value : "",
        groupReset: rgResetToAuto, vnetReset: vnetResetToAuto,
      };
      const draft = targetNameDrafts[getSelectedInstallTarget()];
      rgManuallyEdited = Boolean(draft?.group);
      vnetManuallyEdited = Boolean(draft?.vnet);
      if (rgManuallyEdited) $("resource-group").value = draft.group;
      if (vnetManuallyEdited) $("vnet-name").value = draft.vnet;
      rgResetToAuto = Boolean(draft?.groupReset);
      vnetResetToAuto = Boolean(draft?.vnetReset);
      syncInstallTargetUi();
      renderTelemetryAndArch();
      controls();
    }, listenerOpts);
  });
  if ($("recovery-entra-app-id")) {
    $("recovery-entra-app-id").addEventListener("input", event => {
      if ($("console-entra-app-id")) $("console-entra-app-id").value = event.target.value.trim();
    }, listenerOpts);
  }
  if ($("verify-handoff-btn")) {
    $("verify-handoff-btn").addEventListener("click", async () => {
      const entraAppId = readEntraAppIdForResume();
      if (entraAppId === null) return;
      handoffTried = true;
      await action("verify_handoff", entraAppId ? { console_entra_app_id: entraAppId } : {});
      if (connected && runKind() === "handoff" && status.handoff_verification?.verified === true) submitResumeWithInlineAdjustments();
    }, listenerOpts);
  }
  if ($("copy-failure-handoff")) {
    $("copy-failure-handoff").addEventListener("click", () => {
      const val = status?.last_failure_diagnosis?.handoff_commands || "";
      if (val) copyWithFeedback($("copy-failure-handoff"), val);
    }, listenerOpts);
  }
  if ($("copy-hub-redirect-uri")) {
    $("copy-hub-redirect-uri").addEventListener("click", () => {
      const val = status?.hub_entra_handoff?.redirect_uri || status?.console_url || "";
      if (val) copyWithFeedback($("copy-hub-redirect-uri"), val);
    }, listenerOpts);
  }
  if ($("copy-hub-entra-admin-cli")) {
    $("copy-hub-entra-admin-cli").addEventListener("click", () => {
      const val = status?.hub_entra_handoff?.entra_admin_cli_snippet || "";
      if (val) copyWithFeedback($("copy-hub-entra-admin-cli"), val);
    }, listenerOpts);
  }
  if ($("hub-bind-entra-form")) {
    $("hub-bind-entra-form").addEventListener("submit", event => {
      event.preventDefault();
      const tid = $("hub-bind-tenant-id")?.value?.trim() || "";
      const cid = $("hub-bind-client-id")?.value?.trim() || "";
      const oids = $("hub-bind-operator-ids")?.value?.trim() || "";
      const handoff = status?.hub_entra_handoff || {};
      const liveEnabled = status?.telemetry?.execute_live_enabled === true;
      action("bind_hub_entra", {
        resource_group: handoff.resource_group || status?.guided_profile?.resource_group || "",
        hub_app_name: handoff.hub_app_name || status?.guided_profile?.hub_app_name || "",
        entra_tenant_id: tid,
        entra_client_id: cid,
        entra_operator_ids: oids,
        execute_live: liveEnabled,
      });
    }, listenerOpts);
  }
  if ($("copy-console-url")) {
    $("copy-console-url").addEventListener("click", () => {
      const isHub = status?.guided_profile?.install_target === "lifecycle-hub";
      copyWithFeedback("copy-console-url", safeConsole(status?.console_url), "copiedConsoleUrl", isHub ? "copyLifecycleHubUrl" : "copyConsoleUrl");
    });
  }
  function clearPerEnvironmentTargetInputs({ clearAllowedCidrs = true } = {}) {
    if (clearAllowedCidrs) {
      preservedConsoleAllowedCidrs = "";
      allowedCidrsDiscarded = true;
      if ($("console-allowed-cidrs")) $("console-allowed-cidrs").value = "";
    }
    for (const id of [
      "resource-group", "vnet-name", "vnet-cidr", "private-dns-rg", "egress-mode", "hub-vnet-id", "egress-next-hop-ip",
      "hub-peering-name", "fdai-peering-name",
      "observe-management-group", "observe-reader-group-id", "observe-resource-groups",
      "console-entra-app-id", "console-owner-id",
      "hub-app-name", "hub-image", "hub-entra-tenant-id", "hub-entra-client-id", "hub-entra-operator-ids",
      "hub-bind-tenant-id", "hub-bind-client-id", "hub-bind-operator-ids",
      "naming-org", "naming-system-short", "naming-env", "naming-workload",
      "naming-mgmt", "naming-zone", "naming-prefix", "naming-postfix",
    ]) {
      if ($(id)) $(id).value = "";
    }
    loadedStencilProfileJson = null;
    if ($("stencil-profile-file")) $("stencil-profile-file").value = "";
    if ($("stencil-file-status")) $("stencil-file-status").textContent = "";
    if ($("naming-system")) $("naming-system").value = "fdai";
    if ($("naming-delimiter")) $("naming-delimiter").value = "-";
    const rCaf = qs('input[name="naming-mode"][value="caf"]');
    if (rCaf) rCaf.checked = true;
    namingPresetState = "caf";
    qsa("input[data-tpl]").forEach(el => { el.value = ""; });
    qsa("input[data-tc]").forEach(el => {
      const k = el.getAttribute("data-tc");
      if (k && DEFAULT_TYPE_CODES[k]) el.value = DEFAULT_TYPE_CODES[k];
    });
    for (const k of Object.keys(namingOverrides)) delete namingOverrides[k];
    namingDraft = namingTemplatesDraft = null;
    // The next status sets the network mode that the Hub was started with.
    if ($("private-dns-mode")) $("private-dns-mode").value = "auto";
    if ($("observe-scope")) $("observe-scope").value = "management-group";
    if ($("observe-target-filter")) $("observe-target-filter").value = "";
    setObserveSelected([]);
    if ($("ai-model")) $("ai-model").value = "auto";
  }
  function resetClientFormState({ clearAllowedCidrs = false, clearTargetInputs = false } = {}) {
    if (clearTargetInputs) {
      clearPerEnvironmentTargetInputs({ clearAllowedCidrs });
      const consoleTarget = qs('input[name="install-target"][value="console"]');
      if (consoleTarget) consoleTarget.checked = true;
    } else if (clearAllowedCidrs) {
      preservedConsoleAllowedCidrs = "";
      allowedCidrsDiscarded = true;
      if ($("console-allowed-cidrs")) $("console-allowed-cidrs").value = "";
    } else {
      capturePreservedAllowedCidrs();
    }
    installTargetManuallyEdited = false;
    runtimeManuallyEdited = false;
    dbManuallyEdited = false;
    editionManuallyEdited = false;
    regionManuallyEdited = false;
    networkModeTouched = false;
    observeTouched = false;
    aiModelTouched = false;
    hubManual.vnet = hubManual.hop = false;
    consoleOwnerEdited = false;
    tagsManuallyEdited = false;
    rgManuallyEdited = false;
    rgResetToAuto = false;
    vnetManuallyEdited = false;
    vnetCidrManuallyEdited = false;
    vnetResetToAuto = false;
    targetNameDrafts = {};
    syncInstallTargetUi();
    namingTouched = false;
    namingSyncedFromServer = false;
    userPickedReleaseVersion = false;
    recoveryTagsManuallyEdited = false;
    recoveryRegionManuallyEdited = false;
    recoveryNetworkManuallyEdited = false;
    lastRecoveryTagDiagKey = "";
    lastRecoveryExtraDiagKey = "";
    for (const errId of ["recovery-tags-error", "resource-tags-error", "private-net-error", "rg-error", "vnet-error", "console-entra-app-id-error", "console-owner-id-error"]) {
      if ($(errId)) {
        $(errId).hidden = true;
        $(errId).textContent = "";
      }
    }
  }
  if ($("ready-new-install")) {
    $("ready-new-install").addEventListener("click", () => {
      const hasAccounts = Array.isArray(status?.accounts) && status.accounts.length > 0;
      resetClientFormState({ clearAllowedCidrs: true, clearTargetInputs: true });
      pendingBackTarget = hasAccounts ? 2 : 1;
      action("reset", { clear_target: true });
    });
  }
  if ($("copy-console-ip-allowlist-cli")) {
    $("copy-console-ip-allowlist-cli").addEventListener("click", () => {
      const val = $("console-ip-allowlist-cli")?.textContent || "";
      if (val) copyWithFeedback("copy-console-ip-allowlist-cli", val, "copiedConsoleUrl", "copyConsoleIpAllowlistCli");
    }, listenerOpts);
  }
  if ($("toggle-perm-btn") && $("perm-drawer")) {
    $("toggle-perm-btn").addEventListener("click", () => {
      const drawer = $("perm-drawer");
      const open = !drawer.hidden;
      drawer.hidden = open;
      $("toggle-perm-btn").setAttribute("aria-expanded", String(!open));
      const key = open ? "showPermDetails" : "hidePermDetails";
      $("toggle-perm-btn").dataset.i18n = key;
      $("toggle-perm-btn").textContent = text(key);
    });
  }
  // Compact layouts show the rail summary as a one-line strip of values; the toggle expands it to
  // the labelled list. The wide layout always shows the full list and does not render the toggle.
  if ($("rail-summary-toggle") && $("rail-summary")) {
    $("rail-summary-toggle").addEventListener("click", () => {
      const toggle = $("rail-summary-toggle");
      const open = toggle.getAttribute("aria-expanded") !== "true";
      toggle.setAttribute("aria-expanded", String(open));
      $("rail-summary").dataset.expanded = String(open);
      const key = open ? "hideRailSummary" : "showRailSummary";
      toggle.dataset.i18nAriaLabel = key;
      toggle.setAttribute("aria-label", text(key));
    });
  }
  if ($("theme-toggle")) {
    $("theme-toggle").addEventListener("click", () => {
      const next = document.documentElement.dataset.theme === "dark" || document.body.dataset.theme === "dark"
        ? "light"
        : "dark";
      applySharedTheme(next);
      try { localStorage.setItem(HUB_THEME_KEY, next); } catch { /* ignore */ }
    });
  }
  if ($("region")) {
    $("region").addEventListener("change", () => {
      regionManuallyEdited = true;
      renderTelemetryAndArch();
      controls();
    }, listenerOpts);
  }
  if ($("release-version-select")) {
    $("release-version-select").addEventListener("change", () => {
      userPickedReleaseVersion = true;
      syncReleaseVersionSelect();
    }, listenerOpts);
  }
  qsa('input[name="runtime-platform"]').forEach(node => {
    node.addEventListener("change", () => {
      runtimeManuallyEdited = true;
      dbManuallyEdited = true;
      const val = qs('input[name="runtime-platform"]:checked')?.value || "container-apps";
      if ($("card-runtime-aks")) $("card-runtime-aks").classList.toggle("is-selected", val === "aks");
      if ($("card-runtime-aca")) $("card-runtime-aca").classList.toggle("is-selected", val === "container-apps");
      applyDatabaseMode(defaultDbModeForRuntime(val));
      renderTelemetryAndArch();
    });
  });
  qsa('input[name="database-mode"]').forEach(node => {
    node.addEventListener("change", () => {
      dbManuallyEdited = true;
      const val = qs('input[name="database-mode"]:checked')?.value || "managed";
      if ($("card-db-managed")) $("card-db-managed").classList.toggle("is-selected", val === "managed");
      if ($("card-db-self-hosted")) $("card-db-self-hosted").classList.toggle("is-selected", val === "self-hosted");
      renderTelemetryAndArch();
    });
  });
  function decide(approved, live = false) {
    const review = status?.phase === "review" ? status.review : null;
    // An expired plan can still be declined, so the operator can go back and edit it.
    if (!connected || !review || (approved && !reviewCurrent())) return;
    const body = {
      request_id: status.request_id, review_id: review.id, digest: review.digest,
      approved, confirmation: approved ? (review.confirmation_required || "") : "",
    };
    const serial = $("installation-serial");
    if (approved && live) {
      body.execute_live = true;
      if (networkTestView(status.network_test).needsAck) body.acknowledge_unverified_network = true;
      if (serial.value.trim()) body.installation_serial = serial.value.trim();
      if (!$("installation-report-field").hidden) body.installation_report = $("installation-report").checked;
    }
    serial.value = "";
    mutate("decisions", body);
  }
  $("decision-form").addEventListener("submit", event => { event.preventDefault();
    if (launchAsk !== "deploy" || $("approve").disabled) return;
    launchAsk = "";
    decide(true, true);
  });
  $("decline").addEventListener("click", () => decide(false));
  if ($("dryrun-view-logs")) {
    $("dryrun-view-logs").addEventListener("click", () => {
      openSupportLogDrawer();
    });
  }
  if ($("copy-live-cmd")) $("copy-live-cmd").addEventListener("click", () => copyWithFeedback("copy-live-cmd", $("dryrun-live-cmd")?.textContent?.trim(), "copiedCmd", "copyCmd"));
  if ($("working-return-btn")) $("working-return-btn").addEventListener("click", () => navigateToStep(3));
  qsa('input[name="auth-mode"]').forEach((radio) => {
    radio.addEventListener("change", () => {
      userPickedAuthMode = true;
      const isUami = radio.value === "uami" && radio.checked;
      if ($("managed-identity")) $("managed-identity").checked = isUami;
      if (isUami && $("device-code")) $("device-code").checked = false;
      controls();
    });
  });
  if ($("managed-identity")) {
    $("managed-identity").addEventListener("change", () => {
      userPickedAuthMode = true;
      if ($("managed-identity").checked && $("device-code")) $("device-code").checked = false;
      controls();
    });
  }
  if ($("device-code")) {
    $("device-code").addEventListener("change", () => {
      if ($("device-code").checked && $("managed-identity")) {
        userPickedAuthMode = true;
        $("managed-identity").checked = false;
      }
      controls();
    });
  }
  function renderWorkstationAccounts(rows, disabled) {
    const list = $("workstation-accounts-list");
    if (!list) return;
    $("workstation-accounts").hidden = rows.length === 0;
    // controls() runs on every poll, so a button that did not change keeps its focus.
    const primary = !status?.accounts?.length;
    const key = JSON.stringify([locale, primary, rows]);
    if (list.dataset.key !== key) {
      list.dataset.key = key;
      list.replaceChildren(...rows.map((row, index) => {
        const li = document.createElement("li");
        li.className = "workstation-account";
        const body = document.createElement("div");
        const name = document.createElement("strong");
        name.textContent = row.principal;
        const tenant = document.createElement("span");
        tenant.className = "muted";
        tenant.textContent = `${row.tenant_label || ""} (${row.tenant_id.slice(0, 8)}…)`.trim();
        body.append(name, tenant);
        const button = document.createElement("button");
        button.type = "button";
        button.className = index === 0 && primary ? "" : "secondary";
        button.textContent = text("oneClickLogin");
        button.setAttribute("aria-label", `${text("oneClickLogin")}: ${row.principal}, ${row.tenant_label || row.tenant_id}`);
        button.addEventListener("click", () => {
          if (status?.phase === "ready" || status?.deployment_ready === true) {
            resetClientFormState({ clearAllowedCidrs: true, clearTargetInputs: true });
          }
          autoConnect = "";
          action("login", { workstation_account: { principal: row.principal, tenant_id: row.tenant_id } });
        });
        li.append(body, button);
        return li;
      }));
    }
    list.querySelectorAll("button").forEach(button => { button.disabled = disabled; });
  }
  $("perm-switch-account").addEventListener("click", () => {
    if (navigateToStep(1)) $("login").focus();
  });
  $("login").addEventListener("click", () => {
    autoConnect = "";
    const tenant = $("tenant").value.trim();
    const useDeviceCode = Boolean($("device-code")?.checked);
    const useManagedIdentity = Boolean($("managed-identity")?.checked);
    const managedIdentityId = ($("managed-identity-id")?.value || "").trim();
    const payload = {};
    const resetIfReady = () => {
      if (status?.phase === "ready" || status?.deployment_ready === true) {
        resetClientFormState({ clearAllowedCidrs: true, clearTargetInputs: true });
      }
    };
    if (useManagedIdentity) {
      payload.use_managed_identity = true;
      if (managedIdentityId) {
        const isUuid = /^[0-9a-fA-F]{8}-[0-9a-fA-F]{4}-[0-9a-fA-F]{4}-[0-9a-fA-F]{4}-[0-9a-fA-F]{12}$/.test(managedIdentityId);
        const isArm = /^\/subscriptions\/[^/\s]+\/resourceGroups\/[^/\s]+\/providers\/Microsoft\.ManagedIdentity\/userAssignedIdentities\/[^/\s]+$/i.test(managedIdentityId);
        if (!isUuid && !isArm) return notice("invalidManagedIdentityId");
        payload.managed_identity_id = managedIdentityId;
      }
      resetIfReady();
      action("login", payload);
      return;
    }
    if (tenant) {
      if (!/^[A-Za-z0-9._-]{1,128}$/.test(tenant) || tenant === "." || tenant === "..") return notice("invalidTenant");
      payload.tenant_id = tenant;
    }
    if (useDeviceCode) payload.use_device_code = true;
    resetIfReady();
    action("login", payload);
  });
  if ($("resource-tags")) {
    $("resource-tags").addEventListener("input", () => {
      tagsManuallyEdited = true;
      const errEl = $("resource-tags-error");
      if (errEl) {
        const ok = isValidResourceTagsClient($("resource-tags").value, false);
        errEl.hidden = ok;
        errEl.textContent = ok ? "" : text("invalidResourceTags");
      }
    }, listenerOpts);
  }
  if ($("apply-policy-tags-btn")) {
    $("apply-policy-tags-btn").addEventListener("click", () => {
      const inp = $("resource-tags");
      if (inp && detectedPolicyRequiredTags.length > 0) {
        tagsManuallyEdited = true;
        inp.value = mergeTagKeysIntoTemplate(inp.value, detectedPolicyRequiredTags);
        inp.focus();
      }
    }, listenerOpts);
  }
  if ($("recovery-resource-tags")) {
    $("recovery-resource-tags").addEventListener("input", () => {
      recoveryTagsManuallyEdited = true;
      const errEl = $("recovery-tags-error");
      if (errEl) {
        const ok = isValidResourceTagsClient($("recovery-resource-tags").value, true);
        errEl.hidden = ok;
        errEl.textContent = ok ? "" : text("recoveryTagsIncomplete");
      }
    }, listenerOpts);
  }
  $("console-access-again").addEventListener("click", () => {
    if (consoleAccess.url) checkConsoleAccess(consoleAccess.url);
  }, listenerOpts);
  $("copy-console-access-request").addEventListener("click", () => {
    if (consoleAccess.check?.state === "checked") copyWithFeedback("copy-console-access-request", consoleAccessRequest(consoleAccess.check, consoleAccess.browser, locale, status?.guided_profile?.install_target === "lifecycle-hub" ? "Lifecycle Hub" : "FDAI Console"));
  }, listenerOpts);
  if ($("copy-console-dns-link")) {
    $("copy-console-dns-link").addEventListener("click", () => {
      const val = status?.console_dns_link_cli || "";
      if (val) copyWithFeedback($("copy-console-dns-link"), val);
    }, listenerOpts);
  }
  if ($("copy-console-pending-access")) {
    $("copy-console-pending-access").addEventListener("click", () => {
      const val = status?.console_pending_access_cli || "";
      if (val) copyWithFeedback($("copy-console-pending-access"), val);
    }, listenerOpts);
  }
  if ($("console-sign-in-apply")) {
    $("console-sign-in-apply").addEventListener("click", () => {
      const input = $("console-sign-in-app-id");
      const asked = !$("console-sign-in-app").hidden;
      const appId = asked ? input.value.trim() : "";
      const valid = !asked || (appId !== "" && isValidConsoleEntraAppId(appId));
      $("console-sign-in-app-error").textContent = valid ? "" : text("invalidConsoleEntraAppId");
      $("console-sign-in-app-error").hidden = valid;
      if (!valid) { input.focus(); return; }
      action("resume", appId ? { console_entra_app_id: appId } : {});
    });
  }
  if ($("copy-console-owner-cli")) {
    $("copy-console-owner-cli").addEventListener("click", () => {
      const val = status?.console_owner_handoff?.grant_cli || $("console-owner-handoff-cli")?.textContent || "";
      if (val) copyWithFeedback($("copy-console-owner-cli"), val);
    }, listenerOpts);
  }
  if ($("recovery-region")) {
    $("recovery-region").addEventListener("change", () => {
      recoveryRegionManuallyEdited = true;
    }, listenerOpts);
  }
  if ($("recovery-network-mode")) {
    $("recovery-network-mode").addEventListener("change", () => {
      recoveryNetworkManuallyEdited = true;
      if (status) render();
    }, listenerOpts);
  }
  // A private network needs a reviewed outbound path, which a resume cannot add.
  function recoveryNeedsNewPlan() {
    const box = $("failure-network-recovery-box");
    const mode = $("recovery-network-mode")?.value || "public";
    return Boolean(box && !box.hidden) && mode !== "public" && mode !== (status?.guided_profile?.network_access_mode || "public");
  }
  // The paused card repeats the Step 2 field, because opening Step 2 would discard the checkpoint.
  function readEntraAppIdForResume() {
    const entraAppId = $("console-entra-app-id")?.value?.trim() || "";
    const valid = isValidConsoleEntraAppId(entraAppId);
    const paused = $("failure-entra-recovery-box")?.hidden === false;
    for (const id of ["console-entra-app-id-error", "recovery-entra-app-id-error"]) {
      if (!$(id)) continue;
      $(id).textContent = valid ? "" : text("invalidConsoleEntraAppId");
      $(id).hidden = valid;
    }
    if (valid) return entraAppId;
    notice("invalidConsoleEntraAppId");
    $(paused ? "recovery-entra-app-id" : "console-entra-app-id")?.focus();
    return null;
  }
  function submitResumeWithInlineAdjustments() {
    const entraAppId = readEntraAppIdForResume();
    if (entraAppId === null) return;
    // Resuming keeps the saved Owner unless this sends another one.
    const consoleOwnerId = consoleOwnerValue() || (status?.guided_profile?.console_owner_id ? signedInOwner() : "");
    const consoleOwnerErr = $("console-owner-id-error");
    if (!isValidConsoleOwnerId(consoleOwnerId)) {
      if (consoleOwnerErr) {
        consoleOwnerErr.textContent = text("invalidConsoleOwnerId");
        consoleOwnerErr.hidden = false;
      }
      notice("invalidConsoleOwnerId");
      $("console-owner-id")?.focus();
      return;
    }
    if (consoleOwnerErr) consoleOwnerErr.hidden = true;
    const resumePayload = {
      ...(entraAppId ? { console_entra_app_id: entraAppId } : {}),
      ...(consoleOwnerId ? { console_owner_id: consoleOwnerId } : {}),
    };
    const tagRecBox = $("failure-tag-recovery-box");
    if (tagRecBox && !tagRecBox.hidden && $("recovery-resource-tags")) {
      const recVal = $("recovery-resource-tags").value.trim();
      if (!isValidResourceTagsClient(recVal, true)) {
        if ($("recovery-tags-error")) {
          $("recovery-tags-error").hidden = false;
          $("recovery-tags-error").textContent = text("recoveryTagsIncomplete");
        }
        $("recovery-resource-tags").focus();
        return;
      }
      if ($("recovery-tags-error")) $("recovery-tags-error").hidden = true;
      if ($("resource-tags")) {
        tagsManuallyEdited = true;
        $("resource-tags").value = recVal;
      }
      resumePayload.resource_tags = recVal;
    }
    const regRecBox = $("failure-region-recovery-box");
    if (regRecBox && !regRecBox.hidden && $("recovery-region")) {
      const recRegion = $("recovery-region").value.trim();
      if (recRegion) {
        if ($("region")) {
          syncRegionSelect(recRegion);
          regionManuallyEdited = true;
          $("region").value = recRegion;
        }
        resumePayload.region = recRegion;
      }
    }
    const netRecBox = $("failure-network-recovery-box");
    if (recoveryNeedsNewPlan()) {
      const mode = $("recovery-network-mode").value;
      if (!navigateToStep(2)) return;
      const radio = qs(`input[name="network-access-mode"][value="${escapeAttrValue(mode)}"]`);
      if (radio) radio.checked = true;
      networkModeTouched = true;
      afterResetNotice = "privatePlanNeeded";
      syncNetworkAccessUi();
      return;
    }
    if (netRecBox && !netRecBox.hidden && $("recovery-network-mode")) {
      const recNet = $("recovery-network-mode").value.trim();
      if (recNet) {
        const netRadio = qs(`input[name="network-access-mode"][value="${escapeAttrValue(recNet)}"]`);
        if (netRadio) {
          netRadio.checked = true;
          networkModeTouched = true;
          syncNetworkAccessUi();
        }
        resumePayload.network_access_mode = recNet;
      }
    }
    action("resume", resumePayload);
  }
  if ($("resume")) {
    $("resume").addEventListener("click", submitResumeWithInlineAdjustments);
  }
  if ($("apply-recovery-continue")) {
    $("apply-recovery-continue").addEventListener("click", submitResumeWithInlineAdjustments);
  }
  for (const name of ["accounts", "inspect", "reset"]) {
    if ($(name)) $(name).addEventListener("click", () => {
      if (name === "reset") {
        if (!confirmDestructiveReset()) return;
        const wasReady = status?.phase === "ready" || status?.deployment_ready === true;
        const hasAccounts = Array.isArray(status?.accounts) && status.accounts.length > 0;
        resetClientFormState({ clearAllowedCidrs: wasReady, clearTargetInputs: wasReady });
        if (wasReady) {
          pendingBackTarget = hasAccounts ? 2 : 1;
          action("reset", { clear_target: true });
          return;
        }
      }
      action(name);
    });
  }
  $("refresh").addEventListener("click", () => { notice(""); loadStatus(true); });
  const refreshIfStale = () => {
    if (!isDocumentHidden() && !pending && !loading && !authenticating && (!observedAt || Date.now() - observedAt.getTime() > 5000)) {
      loadStatus(false);
    }
  };
  window.addEventListener("focus", refreshIfStale, listenerOpts);
  if ($("locale")) {
    $("locale").addEventListener("change", () => {
      locale = $("locale").value === "ko" ? "ko" : "en";
      userPickedLocale = true;
      try {
        localStorage.setItem(HUB_LOCALE_KEY, locale);
        localStorage.setItem(SETUP_LOCALE_KEY, locale);
      } catch { /* ignore */ }
      localize();
    });
  }
  document.addEventListener("visibilitychange", () => { clearTimeout(timer); syncLiveTicker(); if (!destroyed && !isDocumentHidden()) loadStatus(); }, listenerOpts);
  async function initialize() {
    let token = !embedded ? new URLSearchParams(location.hash.slice(1)).get("session") : null;
    if (!embedded && location.hash) history.replaceState(null, "", location.pathname + location.search);
    if (token) {
      if (authenticating) { token = null; return; }
      authenticating = true; connected = false; csrf = ""; sessionVersion += 1;
      clearTimeout(timer); notice(""); controls();
      if (status) render();
      try {
        await request("session", { token });
        if (statusTask) await statusTask;
      } catch {
        notice("auth"); $("phase").textContent = text("disconnected"); $("message").textContent = text("auth");
        $("skeleton").hidden = true; $("status-live").setAttribute("aria-busy", "false");
        return;
      } finally { token = null; authenticating = false; controls(); }
    }
    if (!destroyed) await loadStatus();
    if (!destroyed && pendingFreshLaunchReset) {
      pendingFreshLaunchReset = false;
      if (!embedded) {
        try {
          const urlParams = new URLSearchParams(location.search);
          if (urlParams.has("fresh")) {
            urlParams.delete("fresh");
            const nextQs = urlParams.toString();
            history.replaceState(null, "", location.pathname + (nextQs ? `?${nextQs}` : ""));
          }
        } catch { /* ignore */ }
      }
      const canFreshReset = status?.phase === "ready" || status?.deployment_ready === true || isDryRunSuccess(status);
      if (connected && canFreshReset) {
        const hasAccounts = Array.isArray(status.accounts) && status.accounts.length > 0;
        resetClientFormState({ clearAllowedCidrs: true, clearTargetInputs: true });
        const nextTarget = qTarget === "lifecycle-hub" ? "lifecycle-hub" : "console";
        const targetInput = qs(`input[name="install-target"][value="${escapeAttrValue(nextTarget)}"]`);
        if (targetInput) targetInput.checked = true;
        installTargetManuallyEdited = Boolean(qTarget);
        if (qRuntime === "aks" || qRuntime === "container-apps") {
          applyRuntimePlatform(qRuntime);
          runtimeManuallyEdited = true;
        }
        if (qDb === "managed" || qDb === "self-hosted") {
          applyDatabaseMode(qDb);
          dbManuallyEdited = true;
        } else if (qRuntime === "aks" || qRuntime === "container-apps") {
          applyDatabaseMode(defaultDbModeForRuntime(qRuntime));
        }
        if (qEdition && $("edition-select") && Array.from($("edition-select").options).some(opt => opt.value === qEdition)) {
          $("edition-select").value = qEdition;
          editionManuallyEdited = true;
        }
        syncInstallTargetUi();
        pendingBackTarget = hasAccounts ? 2 : 1;
        await action("reset", { clear_target: true });
      }
    }
    await connectSignedInAccount();
  }
  if (!embedded) {
    window.addEventListener("hashchange", () => {
      if (new URLSearchParams(location.hash.slice(1)).has("session")) initialize();
    }, listenerOpts);
  }
  localize();
  initialize();
  return {
    destroy() {
      destroyed = true;
      clearTimeout(timer);
      clearTimeout(observeLookupTimer);
      logResizeObserver?.disconnect();
      if (liveTickerTimer) { clearInterval(liveTickerTimer); liveTickerTimer = null; }
      clearTimeout(serverPreviewTimer);
      if (abortCtrl) abortCtrl.abort();
    },
    setLocale(next) {
      if (next !== "ko" && next !== "en") return;
      if (locale === next) return;
      locale = next;
      userPickedLocale = true;
      localize();
    },
    setTheme(next) {
      if (next === "dark" || next === "light") applySharedTheme(next);
    },
    refresh() {
      if (!destroyed) { notice(""); loadStatus(true); }
    },
    openLogs() {
      if (!destroyed) openSupportLogDrawer();
    },
  };
  }
  mountSetupWizard.helpers = Object.freeze({
    wlCsvEscape, wlTsvEscape, whitelistExportSheets, sheetHtml, buildXlsx, logRowChange, bootstrapErrorMessage, failureCategoryHint,
    describeStopSummary, describeExecutionNotes, firewallWait, orphanDeploymentState, bindExecutionView,
    egressInputError, observeInputError, shortenResourceName, withPageLogs, vnetCidrErrorKey, overlappingRange, freeRangeAfter, onlyHubCandidate, oneClickAccounts, privateAccess, consoleAccessView, consoleAccessSteps, consoleAccessGuide, consoleAccessRequest, networkTestView, networkTestReport, withTestedVnetRange, networkTestSteps, failureTitle, withButtonName, formatDurationSeconds, formatIsoHms, formatElapsedBetween,
  });
  if (typeof window !== "undefined") {
    window.__fdaiMountSetupWizard = mountSetupWizard;
  }
  if (typeof document !== "undefined" && document.body?.dataset?.setupStandalone === "true") {
    mountSetupWizard({ root: document, embedded: false });
  }
})();
