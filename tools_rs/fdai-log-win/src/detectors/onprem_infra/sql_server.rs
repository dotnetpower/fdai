use crate::detectors::active_directory::make_finding;
use crate::model::{ForensicFinding, LogDomain, OnPremEvent, Severity};

pub(super) fn evaluate_command_automation(
    ev: &OnPremEvent,
    domain: LogDomain,
    low_raw: &str,
    out: &mut Vec<ForensicFinding>,
) {
    let sql_provider = ev.provider.to_ascii_lowercase();
    let is_sql_server_record = domain == LogDomain::DatabaseAudit
        || (ev.channel.eq_ignore_ascii_case("Application")
            && (sql_provider == "mssqlserver" || sql_provider.starts_with("mssql$")));
    if is_sql_server_record
        && (low_raw.contains("xp_cmdshell")
            || low_raw.contains("sp_oacreate")
            || low_raw.contains("ole automation procedures"))
    {
        out.push(make_finding(
            ev,
            "DB-MSSQL-XPCMDSHELL-002",
            LogDomain::DatabaseAudit,
            Severity::High,
            String::from("MSSQL xp_cmdshell / OLE Automation activity"),
            ev.target_object.clone(),
            String::from("SQL Server telemetry referenced command or OLE automation functionality. Verify the operation result and any child process separately."),
            String::from("SQL Server 로그에 명령 또는 OLE 자동화 기능이 기록됐습니다. 실제 처리 결과와 자식 프로세스는 별도로 확인하세요."),
        ));
    }
}
