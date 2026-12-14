#[allow(clippy::all, unused_variables, unused_mut, unused_parens, unused_assignments, unreachable_code)]
pub fn assignment_notice_from_record(mut record: std::collections::BTreeMap<String, String>) -> Result<String, &'static str> {
    let case_kind = record.get("case_kind").map(String::as_str).unwrap_or("");
    let schema_version = match case_kind {
        "report_line" => "1.3.0",
        "scoped_duty" => "1.2.0",
        _ => "1.1.0",
    };
    Ok(String::from(schema_version))
}

pub const PUBLIC_EXPORTS: &[&str] = &["assignment_notice_from_record"];
