//! IIS / Exchange Web Operational, Error, Latency, Exfiltration (IISHC-parity + DFIR)
//! and HTTP.sys Kernel Error (`HTTPERR`) Excel worksheets.
#![forbid(unsafe_code)]
#![deny(clippy::all)]

use fdai_contracts::xlsx_workbook::{
    CellValue, ColumnKind, ColumnTotal, DetailSheetSpec, SheetCategory, WorkbookLocale,
};

use crate::model::OnPremAnalysisReport;
use crate::xlsx_report::{col, Masker};

/// Sheet 09: IIS / Web Traffic Overview (VBS Part I — Top URLs, Dynamic ASP/ASPX/ASHX,
/// Hourly Hits & Unique IPs, Bytes per Extension, Top Client IPs, Top User-Agents).
pub(crate) fn build_iis_traffic_sheet(
    report: &OnPremAnalysisReport,
    masker: &Masker,
    loc: WorkbookLocale,
) -> DetailSheetSpec {
    let w = &report.web_stats;
    let mut rows: Vec<Vec<CellValue>> = Vec::new();

    if w.total_requests == 0 {
        rows.push(vec![
            CellValue::Text(String::from("-")),
            CellValue::Text(loc.pick("No IIS / HTTP web logs detected in input.", "입력 로그에 IIS / HTTP 웹 로그가 없습니다.").to_string()),
            CellValue::Integer(0),
            CellValue::Text(String::from("-")),
            CellValue::Integer(0),
            CellValue::Integer(0),
            CellValue::Integer(0),
            CellValue::Text(String::from("-")),
        ]);
    } else {
        // 1. Top Hit URLs
        for u in &w.top_urls {
            rows.push(vec![
                CellValue::Text(loc.pick("1. Top Hit URL", "1. 최다 요청 URL").to_string()),
                CellValue::Text(u.uri.clone()),
                CellValue::Integer(u.hits as i64),
                CellValue::Text(format!("{:.2}%", u.pct_of_total)),
                CellValue::Integer(u.unique_ips as i64),
                CellValue::Integer(u.total_sc_bytes as i64),
                CellValue::Integer(u.total_cs_bytes as i64),
                CellValue::Text(format!(
                    "Errors: {} | Avg {:.1}ms (Max {}ms)",
                    u.error_hits, u.avg_time_ms, u.max_time_ms
                )),
            ]);
        }

        // 2. Top Dynamic Script URLs (.asp/.aspx/.ashx/.asmx/.php/.svc)
        for u in &w.top_dynamic_urls {
            rows.push(vec![
                CellValue::Text(loc.pick("2. Top Dynamic Script (ASP/ASPX/ASHX)", "2. 동적 스크립트 TOP (.asp/.aspx/.ashx)").to_string()),
                CellValue::Text(u.uri.clone()),
                CellValue::Integer(u.hits as i64),
                CellValue::Text(format!("{:.2}%", u.pct_of_total)),
                CellValue::Integer(u.unique_ips as i64),
                CellValue::Integer(u.total_sc_bytes as i64),
                CellValue::Integer(u.total_cs_bytes as i64),
                CellValue::Text(format!(
                    "Errors: {} | Avg {:.1}ms — {}",
                    u.error_hits,
                    u.avg_time_ms,
                    loc.pick("Verify unfamiliar dynamic scripts for webshells.", "낯선 동적 스크립트는 웹셸 여부 확인")
                )),
            ]);
        }

        // 3. Hourly Hit Frequency & Unique Client IPs (Local Time)
        for h in &w.hourly {
            let req_per_ip = if h.unique_client_ips > 0 {
                h.total_requests as f64 / h.unique_client_ips as f64
            } else {
                0.0
            };
            rows.push(vec![
                CellValue::Text(loc.pick("3. Hourly Traffic & Unique IPs", "3. 시간대별 요청 · 고유 IP").to_string()),
                CellValue::Text(h.hour_label.clone()),
                CellValue::Integer(h.total_requests as i64),
                CellValue::Text(format!("{:.1} req/IP", req_per_ip)),
                CellValue::Integer(h.unique_client_ips as i64),
                CellValue::Integer(h.total_sc_bytes as i64),
                CellValue::Integer(h.total_cs_bytes as i64),
                CellValue::Text(format!(
                    "4xx: {} | 5xx: {} | Avg {:.1}ms",
                    h.err_4xx, h.err_5xx, h.avg_time_all_ms
                )),
            ]);
        }

        // 4. Bytes per Extension
        for e in &w.by_extension {
            rows.push(vec![
                CellValue::Text(loc.pick("4. Bytes per Extension", "4. 확장자별 송수신 트래픽").to_string()),
                CellValue::Text(e.extension.clone()),
                CellValue::Integer(e.hits as i64),
                CellValue::Text(format!("sc-bytes {:.2}%", e.pct_sc_bytes)),
                CellValue::Integer(0),
                CellValue::Integer(e.total_sc_bytes as i64),
                CellValue::Integer(e.total_cs_bytes as i64),
                CellValue::Text(format!("Processing time share: {:.2}%", e.pct_time_taken)),
            ]);
        }

        // 5. Top Client IPs
        for ip in &w.top_client_ips {
            rows.push(vec![
                CellValue::Text(loc.pick("5. Top Client IP", "5. 최다 요청 클라이언트 IP").to_string()),
                CellValue::Text(masker.mask_ip(&ip.client_ip)),
                CellValue::Integer(ip.hits as i64),
                CellValue::Text(if ip.is_private { "Private" } else { "PUBLIC" }.to_string()),
                CellValue::Integer(ip.unique_uris as i64),
                CellValue::Integer(ip.total_sc_bytes as i64),
                CellValue::Integer(ip.total_cs_bytes as i64),
                CellValue::Text(format!(
                    "4xx:{} | 5xx:{} | 401/403:{} | UA: {}",
                    ip.err_4xx, ip.err_5xx, ip.auth_401_403, ip.sample_ua
                )),
            ]);
        }

        // 6. Top User-Agents
        for (ua, cnt) in &w.top_user_agents {
            rows.push(vec![
                CellValue::Text(loc.pick("6. Top User-Agent", "6. 주요 User-Agent").to_string()),
                CellValue::Text(ua.clone()),
                CellValue::Integer(*cnt as i64),
                CellValue::Text(format!("{:.2}%", (*cnt as f64 * 100.0) / w.total_requests.max(1) as f64)),
                CellValue::Integer(0),
                CellValue::Integer(0),
                CellValue::Integer(0),
                CellValue::Text(String::from("-")),
            ]);
        }
    }

    DetailSheetSpec {
        id: String::from("iis_web_traffic"),
        name: loc
            .pick("09_IIS_Web_Traffic", "09_IIS웹트래픽현황")
            .to_string(),
        title: loc
            .pick(
                "IIS / Web Traffic Health & Forensic Baseline (URLs, Dynamic Scripts, Hourly, Extensions, IPs)",
                "IIS · 웹 트래픽 종합 현황 (최다 URL · 동적 스크립트 · 시간대별 추이 · 확장자별 전송량 · 상위 IP)",
            )
            .to_string(),
        description: format!(
            "{}={} | {}={} | sc-bytes={} | cs-bytes={} | TZ={}",
            loc.pick("Total Requests", "총 요청"),
            w.total_requests,
            loc.pick("Unique Client IPs", "고유 클라이언트 IP"),
            w.unique_client_ips,
            format_bytes(w.total_sc_bytes),
            format_bytes(w.total_cs_bytes),
            report.tz_label
        ),
        category: SheetCategory::Operations,
        columns: vec![
            col(loc.pick("Section", "분석 구분"), ColumnKind::Text, 24.0, 32.0, false, ColumnTotal::None),
            col(loc.pick("URI / Hour / Extension / IP / UA", "항목 (URL · 시간 · 확장자 · IP · UA)"), ColumnKind::Text, 34.0, 52.0, true, ColumnTotal::None),
            col(loc.pick("Hits / Requests", "요청 건수"), ColumnKind::Integer, 12.0, 16.0, false, ColumnTotal::None),
            col(loc.pick("Share / Ratio", "비율 / 속성"), ColumnKind::Text, 14.0, 18.0, false, ColumnTotal::None),
            col(loc.pick("Unique IPs / URIs", "고유 IP / URI 수"), ColumnKind::Integer, 14.0, 18.0, false, ColumnTotal::None),
            col(loc.pick("sc-bytes (Download)", "응답 바이트(sc-bytes)"), ColumnKind::Integer, 16.0, 20.0, false, ColumnTotal::None),
            col(loc.pick("cs-bytes (Upload)", "요청 바이트(cs-bytes)"), ColumnKind::Integer, 16.0, 20.0, false, ColumnTotal::None),
            col(loc.pick("Operational & Forensic Notes", "운영 · 포렌식 참고 정보"), ColumnKind::Text, 36.0, 56.0, true, ColumnTotal::None),
        ],
        rows,
        freeze_header: true,
        show_totals_row: false,
    }
}

/// Sheet 10: IIS Error & Authentication Statistics (VBS Part II — Status Distribution,
/// Top Errors with `sc-win32-status` explanation, 401/403 Auth Failures, Hourly 4xx/5xx).
pub(crate) fn build_iis_errors_sheet(
    report: &OnPremAnalysisReport,
    loc: WorkbookLocale,
) -> DetailSheetSpec {
    let w = &report.web_stats;
    let mut rows: Vec<Vec<CellValue>> = Vec::new();

    if w.total_requests == 0 {
        rows.push(vec![
            CellValue::Text(String::from("-")),
            CellValue::Text(loc.pick("No IIS / HTTP web logs detected.", "IIS / HTTP 웹 로그가 없습니다.").to_string()),
            CellValue::Text(String::from("-")),
            CellValue::Text(String::from("-")),
            CellValue::Integer(0),
            CellValue::Text(String::from("-")),
            CellValue::Text(String::from("-")),
        ]);
    } else {
        // 1. HTTP Status Code Distribution
        for s in &w.status_distribution {
            rows.push(vec![
                CellValue::Text(loc.pick("1. Status Code Distribution", "1. HTTP 상태코드 분포").to_string()),
                CellValue::Text(format!("HTTP {}", s.status_code)),
                CellValue::Text(s.status_code.to_string()),
                CellValue::Text(String::from("-")),
                CellValue::Integer(s.count as i64),
                CellValue::Text(format!("{:.2}%", s.pct)),
                CellValue::Text(loc.pick(&s.meaning_en, &s.meaning_ko).to_string()),
            ]);
        }

        // 2. Top Errors (sc-status >= 400 grouped by URI + sc-status + sc-substatus + sc-win32-status)
        for e in &w.top_errors {
            let status_lbl = match e.sc_substatus {
                Some(sub) => format!("{}.{sub}", e.sc_status),
                None => e.sc_status.to_string(),
            };
            let win32_lbl = e
                .win32_status
                .map(|c| c.to_string())
                .unwrap_or_else(|| String::from("-"));
            rows.push(vec![
                CellValue::Text(loc.pick("2. Top Error URI (4xx/5xx)", "2. 오류 발생 URL TOP (4xx/5xx)").to_string()),
                CellValue::Text(e.uri.clone()),
                CellValue::Text(status_lbl),
                CellValue::Text(win32_lbl),
                CellValue::Integer(e.count as i64),
                CellValue::Text(format!("{} IPs", e.unique_ips)),
                CellValue::Text(if e.win32_meaning.is_empty() {
                    String::from("-")
                } else {
                    e.win32_meaning.clone()
                }),
            ]);
        }

        // 3. Authentication Failures (401 / 403 — completes original VBS TBD item)
        for e in &w.top_auth_failures {
            let status_lbl = match e.sc_substatus {
                Some(sub) => format!("{}.{sub}", e.sc_status),
                None => e.sc_status.to_string(),
            };
            rows.push(vec![
                CellValue::Text(loc.pick("3. Auth Failure (401/403)", "3. 인증 실패 집중 경로 (401/403)").to_string()),
                CellValue::Text(e.uri.clone()),
                CellValue::Text(status_lbl),
                CellValue::Text(
                    e.win32_status
                        .map(|c| c.to_string())
                        .unwrap_or_else(|| String::from("-")),
                ),
                CellValue::Integer(e.count as i64),
                CellValue::Text(format!("{} IPs", e.unique_ips)),
                CellValue::Text(
                    loc.pick(
                        "Inspect for OWA/IIS password spray, brute-force, or NTFS/auth misconfiguration.",
                        "OWA/IIS 패스워드 스프레이·무차별 대입 또는 인증·권한 설정 오류 여부를 확인하세요.",
                    )
                    .to_string(),
                ),
            ]);
        }

        // 4. Hourly 4xx / 5xx Trend
        for h in &w.hourly {
            if h.err_4xx > 0 || h.err_5xx > 0 {
                rows.push(vec![
                    CellValue::Text(loc.pick("4. Hourly Error Trend", "4. 시간대별 오류 빈도").to_string()),
                    CellValue::Text(h.hour_label.clone()),
                    CellValue::Text(format!("4xx:{} / 5xx:{}", h.err_4xx, h.err_5xx)),
                    CellValue::Text(String::from("-")),
                    CellValue::Integer((h.err_4xx + h.err_5xx) as i64),
                    CellValue::Text(format!("{} IPs", h.unique_client_ips)),
                    CellValue::Text(format!(
                        "Error Avg Latency: {:.1}ms (Total req: {})",
                        h.avg_time_err_ms, h.total_requests
                    )),
                ]);
            }
        }
    }

    DetailSheetSpec {
        id: String::from("iis_errors_auth"),
        name: loc
            .pick("10_IIS_Errors_Auth", "10_IIS오류및인증통계")
            .to_string(),
        title: loc
            .pick(
                "IIS Error Statistics, Win32 Substatus Codes & Authentication Failures (401/403)",
                "IIS 오류 통계 · Win32 상태코드 해설 · 인증 실패(401/403) 심층 분석",
            )
            .to_string(),
        description: format!(
            "4xx={} | 5xx={} | 401/403 Auth Failures={}",
            w.total_4xx, w.total_5xx, w.total_auth_failures
        ),
        category: SheetCategory::Operations,
        columns: vec![
            col(loc.pick("Section", "분석 구분"), ColumnKind::Text, 24.0, 32.0, false, ColumnTotal::None),
            col(loc.pick("URI / Status / Hour", "대상 경로 / 상태 / 시간"), ColumnKind::Text, 34.0, 52.0, true, ColumnTotal::None),
            col(loc.pick("HTTP Status", "HTTP 상태"), ColumnKind::Text, 14.0, 18.0, false, ColumnTotal::None),
            col(loc.pick("Win32 Status", "Win32 코드"), ColumnKind::Text, 12.0, 16.0, false, ColumnTotal::None),
            col(loc.pick("Count", "발생 건수"), ColumnKind::Integer, 12.0, 16.0, false, ColumnTotal::None),
            col(loc.pick("Share / Unique IPs", "비율 / 고유 IP"), ColumnKind::Text, 14.0, 18.0, false, ColumnTotal::None),
            col(loc.pick("Operational / Security Explanation", "장애 · 보안 원인 해설"), ColumnKind::Text, 40.0, 62.0, true, ColumnTotal::None),
        ],
        rows,
        freeze_header: true,
        show_totals_row: false,
    }
}

/// Sheet 11: IIS Latency (Time-Taken Review) & Large Download/Upload Exfiltration Review (VBS Part III+).
pub(crate) fn build_iis_latency_exfil_sheet(
    report: &OnPremAnalysisReport,
    masker: &Masker,
    loc: WorkbookLocale,
) -> DetailSheetSpec {
    let w = &report.web_stats;
    let mut rows: Vec<Vec<CellValue>> = Vec::new();

    if w.total_requests == 0 {
        rows.push(vec![
            CellValue::Text(String::from("-")),
            CellValue::Text(loc.pick("No IIS / HTTP web logs detected.", "IIS / HTTP 웹 로그가 없습니다.").to_string()),
            CellValue::Text(String::from("-")),
            CellValue::Text(String::from("-")),
            CellValue::Integer(0),
            CellValue::Integer(0),
            CellValue::Integer(0),
            CellValue::Text(String::from("-")),
        ]);
    } else {
        // 1. Top 20 Average Longest URLs
        for u in &w.top_avg_slow_urls {
            rows.push(vec![
                CellValue::Text(loc.pick("1. Top Avg Slowest URL", "1. 평균 응답시간 최장 URL TOP").to_string()),
                CellValue::Text(u.uri.clone()),
                CellValue::Text(format!("Hits: {}", u.hits)),
                CellValue::Text(format!("Min {}ms / Max {}ms", u.min_time_ms, u.max_time_ms)),
                CellValue::Integer(u.avg_time_ms.round() as i64),
                CellValue::Integer((u.total_sc_bytes / u.hits.max(1)) as i64),
                CellValue::Integer((u.total_cs_bytes / u.hits.max(1)) as i64),
                CellValue::Text(format!("Errors: {} | Unique IPs: {}", u.error_hits, u.unique_ips)),
            ]);
        }

        // 2. Top 50 Single Longest Requests (SQLi WAITFOR / Webshell RCE / Bottleneck)
        for r in &w.top_single_slow_requests {
            rows.push(vec![
                CellValue::Text(loc.pick("2. Top 50 Single Slowest Req", "2. 단일 최장 응답 요청 TOP 50").to_string()),
                CellValue::Text(format!("{} {}", r.method, r.uri)),
                CellValue::Text(r.timestamp_display.clone()),
                CellValue::Text(masker.mask_ip(&r.client_ip)),
                CellValue::Integer(r.time_taken_ms as i64),
                CellValue::Integer(r.sc_bytes as i64),
                CellValue::Integer(r.cs_bytes as i64),
                CellValue::Text(format!(
                    "HTTP {} | Win32 {:?} | Query: {} | {}",
                    r.status, r.win32_status, r.query_excerpt, r.source_pointer
                )),
            ]);
        }

        // 3. Hourly Average Response Time (All vs 2xx OK vs 4xx/5xx Err)
        for h in &w.hourly {
            rows.push(vec![
                CellValue::Text(loc.pick("3. Hourly Avg Response Time", "3. 시간대별 평균 응답시간(ms)").to_string()),
                CellValue::Text(h.hour_label.clone()),
                CellValue::Text(format!("Req: {}", h.total_requests)),
                CellValue::Text(format!("2xx {:.1}ms | Err {:.1}ms", h.avg_time_ok_ms, h.avg_time_err_ms)),
                CellValue::Integer(h.avg_time_all_ms.round() as i64),
                CellValue::Integer(h.total_sc_bytes as i64),
                CellValue::Integer(h.total_cs_bytes as i64),
                CellValue::Text(format!("4xx: {} | 5xx: {}", h.err_4xx, h.err_5xx)),
            ]);
        }

        // 4. Processing Time per Extension
        for e in &w.by_extension {
            if e.total_time_ms > 0 {
                rows.push(vec![
                    CellValue::Text(loc.pick("4. Processing Time / Ext", "4. 확장자별 누적 처리시간 비중").to_string()),
                    CellValue::Text(e.extension.clone()),
                    CellValue::Text(format!("Hits: {}", e.hits)),
                    CellValue::Text(format!("{:.2}% of total CPU/time", e.pct_time_taken)),
                    CellValue::Integer(e.total_time_ms as i64),
                    CellValue::Integer(e.total_sc_bytes as i64),
                    CellValue::Integer(e.total_cs_bytes as i64),
                    CellValue::Text(format!("sc-bytes share: {:.2}%", e.pct_sc_bytes)),
                ]);
            }
        }

        // 5. Large Downloads (Potential Exfiltration)
        for r in &w.top_large_downloads {
            rows.push(vec![
                CellValue::Text(loc.pick("5. Large Download (Exfil Check)", "5. 대용량 다운로드 (유출 점검)").to_string()),
                CellValue::Text(format!("{} {}", r.method, r.uri)),
                CellValue::Text(r.timestamp_display.clone()),
                CellValue::Text(masker.mask_ip(&r.client_ip)),
                CellValue::Integer(r.time_taken_ms as i64),
                CellValue::Integer(r.sc_bytes as i64),
                CellValue::Integer(r.cs_bytes as i64),
                CellValue::Text(format!("HTTP {} | {}", r.status, r.source_pointer)),
            ]);
        }

        // 6. Large Uploads (Potential Webshell / Tool Upload)
        for r in &w.top_large_uploads {
            rows.push(vec![
                CellValue::Text(loc.pick("6. Large Upload (Drop Check)", "6. 대용량 업로드 (웹셸/도구 점검)").to_string()),
                CellValue::Text(format!("{} {}", r.method, r.uri)),
                CellValue::Text(r.timestamp_display.clone()),
                CellValue::Text(masker.mask_ip(&r.client_ip)),
                CellValue::Integer(r.time_taken_ms as i64),
                CellValue::Integer(r.sc_bytes as i64),
                CellValue::Integer(r.cs_bytes as i64),
                CellValue::Text(format!("HTTP {} | {}", r.status, r.source_pointer)),
            ]);
        }
    }

    DetailSheetSpec {
        id: String::from("iis_latency_exfil"),
        name: loc
            .pick("11_IIS_Latency_Exfil", "11_IIS응답시간및유출")
            .to_string(),
        title: loc
            .pick(
                "IIS Response Time (Time-Taken) Review & Large Transfer Exfiltration/Upload Analysis",
                "IIS 응답시간(time-taken) 병목 진단 · 대용량 다운로드(유출)/업로드(웹셸) 분석",
            )
            .to_string(),
        description: format!(
            "Avg={:.1}ms | Max={}ms | Total sc-bytes={} | Total cs-bytes={}",
            w.avg_time_taken_ms,
            w.max_time_taken_ms,
            format_bytes(w.total_sc_bytes),
            format_bytes(w.total_cs_bytes)
        ),
        category: SheetCategory::Operations,
        columns: vec![
            col(loc.pick("Section", "분석 구분"), ColumnKind::Text, 24.0, 32.0, false, ColumnTotal::None),
            col(loc.pick("URI / Hour / Extension", "대상 URL / 시간 / 확장자"), ColumnKind::Text, 32.0, 48.0, true, ColumnTotal::None),
            col(loc.pick("When / Hits", "시각 / 요청 수"), ColumnKind::Text, 18.0, 26.0, false, ColumnTotal::None),
            col(loc.pick("Client IP / Range", "클라이언트 IP / 범위"), ColumnKind::Text, 18.0, 26.0, false, ColumnTotal::None),
            col(loc.pick("Time Taken (ms)", "응답/처리시간 (ms)"), ColumnKind::Integer, 14.0, 18.0, false, ColumnTotal::None),
            col(loc.pick("sc-bytes (Down)", "응답 바이트"), ColumnKind::Integer, 14.0, 18.0, false, ColumnTotal::None),
            col(loc.pick("cs-bytes (Up)", "요청 바이트"), ColumnKind::Integer, 14.0, 18.0, false, ColumnTotal::None),
            col(loc.pick("Detail & Source", "상세 · 증거 위치"), ColumnKind::Text, 34.0, 52.0, true, ColumnTotal::None),
        ],
        rows,
        freeze_header: true,
        show_totals_row: false,
    }
}

/// Sheet 12: Windows HTTP.sys Kernel Error Log (`HTTPERR`) Analysis.
pub(crate) fn build_httperr_sheet(
    report: &OnPremAnalysisReport,
    masker: &Masker,
    loc: WorkbookLocale,
) -> DetailSheetSpec {
    let h = &report.httperr_stats;
    let mut rows: Vec<Vec<CellValue>> = Vec::new();

    if h.total_errors == 0 {
        rows.push(vec![
            CellValue::Text(String::from("-")),
            CellValue::Text(
                loc.pick(
                    "No HTTP.sys HTTPERR logs (`C:\\Windows\\System32\\LogFiles\\HTTPERR`) were present in input.",
                    "입력 로그에 Windows HTTP.sys 커널 오류 로그(HTTPERR)가 없습니다.",
                )
                .to_string(),
            ),
            CellValue::Integer(0),
            CellValue::Text(String::from("-")),
            CellValue::Text(String::from("-")),
            CellValue::Text(String::from("-")),
        ]);
    } else {
        // 1. Reason (`s-reason`) breakdown with plain-language explanations
        for r in &h.by_reason {
            rows.push(vec![
                CellValue::Text(loc.pick("1. HTTPERR Reason", "1. 커널 오류 사유(s-reason)").to_string()),
                CellValue::Text(r.reason.clone()),
                CellValue::Integer(r.count as i64),
                CellValue::Text(format!("{:.1}% ({} IPs)", r.pct, r.unique_ips)),
                CellValue::Text(r.severity_hint.clone()),
                CellValue::Text(loc.pick(&r.explanation_en, &r.explanation_ko).to_string()),
            ]);
        }

        // 2. AppPool Queue (`s-queuename`) saturation
        for (q, cnt) in &h.by_queue {
            rows.push(vec![
                CellValue::Text(loc.pick("2. AppPool Queue", "2. AppPool 큐(s-queuename)").to_string()),
                CellValue::Text(q.clone()),
                CellValue::Integer(*cnt as i64),
                CellValue::Text(String::from("-")),
                CellValue::Text(String::from("APPPOOL")),
                CellValue::Text(
                    loc.pick(
                        "Inspect IIS Application Pool stability, worker crashes, and queue limits.",
                        "해당 IIS 응용 프로그램 풀의 워커 크래시·재시작·큐 한도를 점검하세요.",
                    )
                    .to_string(),
                ),
            ]);
        }

        // 3. Top Offending Client IPs
        for (ip, cnt, top_reason) in &h.top_client_ips {
            rows.push(vec![
                CellValue::Text(loc.pick("3. Top Client IP", "3. 상위 유발 IP").to_string()),
                CellValue::Text(masker.mask_ip(ip)),
                CellValue::Integer(*cnt as i64),
                CellValue::Text(top_reason.clone()),
                CellValue::Text(String::from("IP")),
                CellValue::Text(
                    loc.pick(
                        "Correlate with IIS W3C logs and WAF/firewall for Slowloris or exploit probing.",
                        "동일 IP의 IIS 로그·방화벽과 대조해 DoS/익스플로잇 탐색 여부를 확인하세요.",
                    )
                    .to_string(),
                ),
            ]);
        }

        // 4. Hourly HTTPERR Trend
        for hb in &h.hourly {
            rows.push(vec![
                CellValue::Text(loc.pick("4. Hourly Trend", "4. 시간대별 발생 추이").to_string()),
                CellValue::Text(hb.hour_label.clone()),
                CellValue::Integer(hb.total_errors as i64),
                CellValue::Text(format!("{} IPs", hb.unique_ips)),
                CellValue::Text(hb.top_reason.clone()),
                CellValue::Text(String::from("-")),
            ]);
        }

        // 5. Sample HTTPERR rows
        for s in h.samples.iter().take(100) {
            rows.push(vec![
                CellValue::Text(loc.pick("5. Sample Event", "5. 상세 이벤트 샘플").to_string()),
                CellValue::Text(format!("{} {} -> {}", s.timestamp_display, masker.mask_ip(&s.client_ip), s.server_ip_port)),
                CellValue::Integer(1),
                CellValue::Text(format!("HTTP {} | {}", s.status, s.reason)),
                CellValue::Text(if s.queue_name.is_empty() { String::from("-") } else { s.queue_name.clone() }),
                CellValue::Text(format!("{} {} ({})", s.method, s.uri, s.source_pointer)),
            ]);
        }
    }

    DetailSheetSpec {
        id: String::from("httperr_kernel"),
        name: loc
            .pick("12_HTTPERR_Kernel", "12_HTTPERR커널오류")
            .to_string(),
        title: loc
            .pick(
                "Windows HTTP.sys Kernel Error Log (HTTPERR) — Exploit Probes, Slowloris & AppPool Drops",
                "Windows HTTP.sys 커널 오류 로그(HTTPERR) 분석 — 비정상 익스플로잇 · Slowloris · AppPool 드롭",
            )
            .to_string(),
        description: format!(
            "Total={} | Unique IPs={} | AppPool Drops={} | Malformed Probes={} | Slow Timers={}",
            h.total_errors,
            h.unique_client_ips,
            h.app_pool_drop_count,
            h.malformed_probe_count,
            h.slow_timer_count
        ),
        category: SheetCategory::Security,
        columns: vec![
            col(loc.pick("Section", "분석 구분"), ColumnKind::Text, 22.0, 28.0, false, ColumnTotal::None),
            col(loc.pick("Reason / Queue / IP / Sample", "오류 사유 / 큐 / IP / 상세"), ColumnKind::Text, 34.0, 50.0, true, ColumnTotal::None),
            col(loc.pick("Count", "건수"), ColumnKind::Integer, 12.0, 16.0, false, ColumnTotal::None),
            col(loc.pick("Share / Status", "비율 / 상태"), ColumnKind::Text, 18.0, 26.0, false, ColumnTotal::None),
            col(loc.pick("Severity / Queue", "위험도 / 큐"), ColumnKind::StatusBadge, 16.0, 22.0, false, ColumnTotal::None),
            col(loc.pick("Kernel & Security Explanation", "커널 · 보안 원인 해설"), ColumnKind::Text, 44.0, 66.0, true, ColumnTotal::None),
        ],
        rows,
        freeze_header: true,
        show_totals_row: false,
    }
}

fn format_bytes(b: u64) -> String {
    const KB: f64 = 1024.0;
    const MB: f64 = 1024.0 * 1024.0;
    const GB: f64 = 1024.0 * 1024.0 * 1024.0;
    let bf = b as f64;
    if bf >= GB {
        format!("{:.2} GB", bf / GB)
    } else if bf >= MB {
        format!("{:.2} MB", bf / MB)
    } else if bf >= KB {
        format!("{:.1} KB", bf / KB)
    } else {
        format!("{b} B")
    }
}
