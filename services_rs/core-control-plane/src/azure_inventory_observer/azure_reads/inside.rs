// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

//! What only the system inside a virtual machine knows. The fixed commands run only on a machine that the person
//! agreed to, and only with the right of a person: the identity of FDAI never runs anything inside a machine.

use super::*;
use fdai_domain_core::conversation_grounding::vm_inside;
use fdai_domain_core::telemetry_governance::redact_untrusted_log_payload;

const COMPUTE_API: &str = "2024-07-01";
/// Azure needs most of this to reach the agent. The commands themselves take a few seconds.
pub(super) const DEADLINE: Duration = Duration::from_secs(75);
const ASKS: &str = "the commands inside a machine run only after the person agreed. The card under the answer shows them";

/// Why nothing can be run now, when that is so.
fn not_ready(view: &Value) -> Option<String> {
    let power = view["statuses"].as_array().into_iter().flatten().filter_map(|one| one["code"].as_str()).find_map(|code| code.strip_prefix("PowerState/")).unwrap_or("unknown");
    if power != "running" {
        return Some(format!("the machine is {power}, so nothing inside can be read"));
    }
    let agent = view["vmAgent"]["statuses"][0]["displayStatus"].as_str().unwrap_or("does not report");
    (agent != "Ready").then(|| format!("the agent of Azure inside the machine is: {agent}. Without it no command reaches the system, and the machine may hang, have no network or have no agent"))
}

/// The lines of an answer of Run Command. Linux puts both outputs into one text.
fn output_lines(answer: &Value) -> Vec<String> {
    let of = |one: &Value| one["message"].as_str().unwrap_or("").to_string();
    let all = answer["value"].as_array().or_else(|| answer["properties"]["output"]["value"].as_array());
    let text = all.into_iter().flatten().filter(|one| !one["code"].as_str().unwrap_or("").contains("StdErr")).map(of).collect::<Vec<_>>().join("\n");
    let text = text.split("[stderr]").next().unwrap_or("");
    let text = text.split_once("[stdout]").map_or(text, |(_, rest)| rest);
    let clean = |line: &str| redact_untrusted_log_payload(line.trim_end()).sanitized.chars().take(300).collect::<String>();
    text.lines().filter(|line| !line.trim().is_empty()).map(clean).collect()
}

impl Reader<'_> {
    pub(super) async fn inside(&self, read: &Value) -> Result<Found, String> {
        let id = self.one_target(read, &["/virtualmachines/"], "a virtual machine").await?;
        let own = [id.clone()];
        let view = format!("{id}/instanceView?api-version={COMPUTE_API}");
        let (own, view) = tokio::join!(self.rows_by_id(&own, "os = tostring(properties.storageProfile.osDisk.osType)"), self.get(&view));
        let (own, view) = (own?, view?);
        if let Some(why) = not_ready(&view) {
            return Ok(Found { lines: vec![why], total: 1, notes: vec![String::from("read \"boot\" for the record of its start")], ..Found::default() });
        }
        let windows = own.first().is_some_and(|row| row["os"] == "Windows");
        let service = read["service"].as_str().unwrap_or("");
        let agreed = strings(read, "agreed").iter().any(|one| one.eq_ignore_ascii_case(&id));
        let of_person = denied_reads::person().is_some() || denied_reads::account_of(self.token).1;
        if !agreed || !of_person {
            denied_reads::note_inside_a_machine(&id, self.token, json!({"windows": windows, "service": service}));
            return Err(String::from(ASKS));
        }
        let lines: Vec<String> = vm_inside::commands(windows, service).lines().map(String::from).collect();
        let body = json!({"commandId": if windows { "RunPowerShellScript" } else { "RunShellScript" }, "script": lines});
        let answer = self.run_command(&id, body).await.map_err(|why| {
            if why.contains("Conflict") || why.contains("409") { String::from("another command is running inside this machine just now. Ask again in a minute") } else { why }
        })?;
        let lines = output_lines(&answer);
        if lines.is_empty() {
            return Err(String::from("the commands ran and gave no output"));
        }
        let mut notes = vec![String::from("these values are from inside the machine at this moment. A part without lines found nothing")];
        if !lines[0].starts_with("==") {
            notes.push(String::from("Azure keeps only the end of a long output, so the first parts are missing"));
        }
        Ok(Found { total: lines.len(), lines, notes, ..Found::default() })
    }

    async fn run_command(&self, id: &str, body: Value) -> Result<Value, String> {
        let url = format!("{}{id}/runCommand?api-version={COMPUTE_API}", self.base);
        let (answer, later) = send_arm_json_later(Method::POST, &url, self.token, Some(body)).await?;
        let Some(later) = later else { return Ok(answer) };
        let url = validate_arm_next_link(&later, self.base.starts_with("http://"))?;
        // The deadline of the read ends this.
        loop {
            tokio::time::sleep(Duration::from_secs(2)).await;
            let (answer, later) = send_arm_json_later(Method::GET, &url, self.token, None).await?;
            match answer["status"].as_str() {
                Some("InProgress" | "Running" | "Accepted") => {}
                Some("Failed" | "Canceled") => return Err(format!("the commands did not run: {}", answer["error"]["message"].as_str().unwrap_or("no reason was given"))),
                _ if later.is_none() && (answer["value"].is_array() || answer["properties"]["output"].is_object()) => return Ok(answer),
                _ if later.is_none() && answer.is_object() && answer["status"] == "Succeeded" => return Ok(answer),
                _ => {}
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_machine_that_is_off_or_silent_is_not_asked() {
        let view = |power: &str, agent: Value| json!({"statuses": [{"code": "ProvisioningState/succeeded"}, {"code": format!("PowerState/{power}")}], "vmAgent": {"statuses": [{"displayStatus": agent}]}});
        assert!(not_ready(&view("deallocated", Value::Null)).unwrap().contains("is deallocated"));
        assert!(not_ready(&view("running", json!("Not Ready"))).unwrap().contains("Not Ready"));
        assert_eq!(not_ready(&view("running", json!("Ready"))), None);
    }

    #[test]
    fn only_the_output_remains_and_secrets_are_hidden() {
        let linux = json!({"value": [{"code": "ProvisioningState/succeeded", "message": "Enable succeeded: \n[stdout]\n== up\n 10:00 up 3 days\n\nsshd: password=abc12345\n\n[stderr]\nnoise\n"}]});
        let lines = output_lines(&linux);
        assert_eq!((lines.len(), lines[0].as_str()), (3, "== up"));
        assert!(!lines.join("").contains("abc12345") && !lines.join("").contains("noise"), "{lines:?}");
        let windows = json!({"properties": {"output": {"value": [{"code": "ComponentStatus/StdOut/succeeded", "message": "== up\r\nsince 1"}, {"code": "ComponentStatus/StdErr/succeeded", "message": "bad"}]}}});
        assert_eq!(output_lines(&windows), ["== up", "since 1"]);
    }
}
