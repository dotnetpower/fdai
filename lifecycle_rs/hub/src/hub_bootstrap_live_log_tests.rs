use super::*;

fn parsed(raw: &str) -> Option<(&'static str, String)> {
    parse_script_line(raw)
}

#[test]
fn only_progress_lines_of_the_script_are_shown() {
    let info = |m: &str| Some(("info", m.to_string()));
    assert_eq!(parsed("[deploy-console-azure] Waiting for the subnet...\n"), info("Waiting for the subnet..."));
    assert_eq!(parsed("[deploy-console-azure] NOTE: reusing the VNet"), info("reusing the VNet"));
    assert_eq!(parsed("[deploy-console-azure] WARN: slow"), Some(("warn", String::from("slow"))));
    assert_eq!(parsed("ERROR: failed to bind"), Some(("error", String::from("failed to bind"))));
    for raw in [
        "",
        "[deploy-console-azure] ",
        "{\"id\": \"/subscriptions/x\"}",
        "FDAI_STAGE_START=database",
        "[deploy-console-azure] FDAI_STAGE_START=database",
        "--- FDAI_PRIVILEGED_HANDOFF_BEGIN (azure_dns_admin) ---",
        "[2026-12-25] not a script tag",
    ] {
        assert_eq!(parsed(raw), None, "{raw}");
    }
}

#[test]
fn shown_lines_are_redacted_and_bounded() {
    let (_, message) = parsed("[deploy-console-azure] \u{1b}[32mpassword=hunter2secret\u{1b}[0m set").unwrap();
    assert!(!message.contains("hunter2secret") && !message.contains('\u{1b}'), "{message}");
    let (_, long) = parsed(&format!("[deploy-console-azure] {}", "가".repeat(900))).unwrap();
    assert_eq!(long.chars().count(), MAX_LIVE_LINE_CHARS + 3);
}

#[test]
fn lines_belong_to_the_running_job_and_its_stage() {
    let mut s = new_bootstrap_session(BootstrapDefaults::from_env());
    let mut exec = crate::hub_bootstrap::remediation_tests::sample_exec("running", &[]);
    exec.job_id = String::from("job-1");
    exec.current_stage = Some(String::from("runtime_infra"));
    s.execution = Some(exec);
    let before = s.logs.len();

    s.push_script_line("older-job", None, "[deploy-console-azure] from an older job");
    assert_eq!(s.logs.len(), before);

    s.push_script_line("job-1", Some("ABCD-1234"), "[deploy-console-azure] Creating env for abcd-1234");
    s.push_script_line("job-1", Some("ABCD-1234"), "[deploy-console-azure] Creating env for ABCD-1234");
    let added: Vec<_> = s.logs[before..].iter().map(|e| (e.stage.as_str(), e.message.as_str())).collect();
    assert_eq!(added, [("runtime_infra", "Creating env for [REDACTED]")]);

    s.execution.as_mut().unwrap().status = String::from("failed");
    s.push_script_line("job-1", None, "[deploy-console-azure] too late");
    assert_eq!(s.logs.len(), before + 1);
}

#[test]
fn a_blocked_address_stays_as_a_note_until_it_answers() {
    let mut s = new_bootstrap_session(BootstrapDefaults::from_env());
    let mut exec = crate::hub_bootstrap::remediation_tests::sample_exec("running", &[]);
    exec.job_id = String::from("job-1");
    s.execution = Some(exec);
    for host in ["hub.example", "graph.example"] {
        let line = format!("[network-egress] WARN: {host} is blocked from the new network. The installation continues. A part does not work. Allow it on the firewall at any time; nothing must be installed again.");
        s.push_script_line("job-1", None, &line);
        s.push_script_line("job-1", None, &line);
    }
    s.push_script_line("job-1", None, "[network-egress] graph.example answers now from the new network.");
    assert_eq!(s.execution.unwrap().notes, ["address_blocked: hub.example: A part does not work."]);
}
