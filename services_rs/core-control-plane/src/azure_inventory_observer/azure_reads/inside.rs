// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

//! What only the system inside a virtual machine or a pod knows. The fixed commands run only where the person
//! agreed to them, and only with the right of a person: the identity of FDAI never runs anything there.

use super::*;
use fdai_domain_core::conversation_grounding::inside_looks;
use fdai_domain_core::telemetry_governance::redact_untrusted_log_payload;

const COMPUTE_API: &str = "2024-07-01";
const CLUSTER_API: &str = "2024-05-01";
/// The cluster answers only to an account that signed in to the cluster itself, which a lent sign-in of Azure did not.
const OWN_SIGN_IN: &str = "this cluster takes commands only from an account that signed in to the cluster itself, which the Azure sign-in does not cover. The person can run the same look with az aks command invoke";

/// Azure needs most of this to reach the agent. Most commands themselves take a few seconds.
pub(super) fn deadline(read: &Value) -> Duration {
    Duration::from_secs(if read["look"] == "cpu" { 80 + inside_looks::CPU_SECONDS } else { 75 })
}

/// Why no command reaches a pod of this cluster, when that is so.
fn cluster_not_ready(own: &Value) -> Option<String> {
    let power = own["powerState"]["code"].as_str().unwrap_or("Running");
    if power != "Running" {
        return Some(format!("the cluster is {}, so nothing inside can be read", power.to_lowercase()));
    }
    (own["apiServerAccessProfile"]["disableRunCommand"] == true).then(|| String::from("the cluster has running commands switched off (disableRunCommand), so nothing inside a pod can be read this way"))
}

/// The name under which a client reaches a resource, from its settings.
fn host_of(own: &Value) -> Option<String> {
    let plain = ["fullyQualifiedDomainName", "defaultHostName", "loginServer", "hostName"].iter().find_map(|key| own[*key].as_str());
    let inner = own["configuration"]["ingress"]["fqdn"].as_str();
    let address = [&own["vaultUri"], &own["documentEndpoint"], &own["serviceBusEndpoint"], &own["primaryEndpoints"]["blob"], &own["endpoint"]].iter().find_map(|value| value.as_str());
    let host = plain.or(inner).or(address)?;
    let host = host.split("://").last().unwrap_or("").split(['/', ':']).next().unwrap_or("");
    inside_looks::is_host(host).then(|| host.to_string())
}

/// What the tries of a connection say, as a step of the drawn way.
fn tested(lines: &[String]) -> Option<Value> {
    let (open, all) = inside_looks::tries(lines);
    (all > 0).then(|| json!({"of": "real test", "is": if open > 0 { "open" } else { "blocked" }, "names": format!("{open}/{all}")}))
}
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
    if let Some(logs) = answer["properties"]["logs"].as_str() {
        return plain_lines(logs);
    }
    let all = answer["value"].as_array().or_else(|| answer["properties"]["output"]["value"].as_array());
    let text = all.into_iter().flatten().filter(|one| !one["code"].as_str().unwrap_or("").contains("StdErr")).map(of).collect::<Vec<_>>().join("\n");
    let text = text.split("[stderr]").next().unwrap_or("");
    let text = text.split_once("[stdout]").map_or(text, |(_, rest)| rest);
    plain_lines(text)
}

fn plain_lines(text: &str) -> Vec<String> {
    let clean = |line: &str| redact_untrusted_log_payload(line.trim_end()).sanitized.chars().take(300).collect::<String>();
    text.lines().filter(|line| !line.trim().is_empty()).take(120).map(clean).collect()
}

impl Reader<'_> {
    pub(super) async fn inside(&self, read: &Value) -> Result<Found, String> {
        let id = self.one_target(read, &["/virtualmachines/", "/managedclusters/", "/microsoft.web/sites/"], "a virtual machine, an AKS cluster with a pod, or a web app").await?;
        let low_id = id.to_ascii_lowercase();
        if low_id.contains("/sites/") {
            return self.app_processes(&id).await;
        }
        let (in_cluster, has_pod) = (low_id.contains("/managedclusters/"), read["pod"].is_string());
        if in_cluster != has_pod {
            return Err(String::from(if in_cluster { "a look inside a cluster needs the \"pod\" and its \"namespace\". Read them with cluster first" } else { "\"pod\" belongs to an AKS cluster, and this is a virtual machine" }));
        }
        let (windows, not_ready) = if in_cluster {
            let row = self.rows_by_id(std::slice::from_ref(&id), "properties").await?.into_iter().next().unwrap_or_default();
            if row["properties"]["aadProfile"].is_object() {
                return Err(String::from(OWN_SIGN_IN));
            }
            (false, cluster_not_ready(&row["properties"]))
        } else {
            let own = [id.clone()];
            let view = format!("{id}/instanceView?api-version={COMPUTE_API}");
            let (own, view) = tokio::join!(self.rows_by_id(&own, "os = tostring(properties.storageProfile.osDisk.osType)"), self.get(&view));
            (own?.first().is_some_and(|row| row["os"] == "Windows"), not_ready(&view?))
        };
        if let Some(why) = not_ready {
            return Ok(Found { lines: vec![why], total: 1, notes: if in_cluster { Vec::new() } else { vec![String::from("read \"boot\" for the record of its start")] }, ..Found::default() });
        }
        let mut ask = inside_looks::checked(read)?;
        let is_reach = ask["look"] == "reach";
        if is_reach {
            ask["host"] = json!(self.host_for(&ask, in_cluster).await?);
        }
        let agreed = strings(read, "agreed").iter().any(|one| one.eq_ignore_ascii_case(&id));
        let of_person = denied_reads::person().is_some() || denied_reads::account_of(self.token).1;
        if !agreed || !of_person {
            ask["windows"] = json!(windows);
            denied_reads::note_inside(&id, self.token, ask);
            return Err(String::from(ASKS));
        }
        let commands = inside_looks::commands(&id, windows, &ask);
        let body = if in_cluster {
            json!({"command": commands, "context": ""})
        } else {
            json!({"commandId": if windows { "RunPowerShellScript" } else { "RunShellScript" }, "script": commands.lines().collect::<Vec<_>>()})
        };
        // The settings on the way are read beside the real test, so that the drawing shows both.
        let way = async {
            let to = ask["to"].as_str().unwrap_or("");
            if !is_reach || in_cluster || (to.contains('.') && !to.starts_with('/') && to.parse::<std::net::Ipv4Addr>().is_err()) {
                return None;
            }
            self.path(&json!({"from": id, "to": to, "port": ask["port"], "protocol": "tcp"})).await.ok()
        };
        let (answer, way) = tokio::join!(self.run_command(&id, if in_cluster { CLUSTER_API } else { COMPUTE_API }, body), way);
        let answer = answer.map_err(|why| {
            if why.contains("Conflict") || why.contains("409") { String::from("another command is running inside this machine just now. Ask again in a minute") } else { why }
        })?;
        let mut lines = output_lines(&answer);
        if lines.is_empty() {
            return Err(String::from("the commands ran and gave no output"));
        }
        if in_cluster && !lines[0].starts_with("==") {
            let said = lines.iter().take(3).cloned().collect::<Vec<_>>().join(" ");
            return Err(format!("nothing could be read inside the pod: {said}{}", if said.contains("\"sh\"") || said.contains("executable file not found") { ". Its image has no shell" } else { "" }));
        }
        let mut notes = vec![format!("these values are from inside the {} at this moment. A part without lines found nothing", if in_cluster { "pod" } else { "machine" })];
        if !lines[0].starts_with("==") {
            notes.push(String::from("Azure keeps only the end of a long output, so the first parts are missing"));
        }
        let mut drawn = Value::Null;
        if is_reach {
            let name = |id: &str| id.rsplit('/').next().unwrap_or("").to_string();
            let from = if in_cluster { ask["pod"].as_str().unwrap_or("").to_string() } else { name(&id) };
            drawn = json!({"from": {"name": from, "address": ""}, "to": {"name": name(ask["to"].as_str().unwrap_or("")), "address": ""}, "port": ask["port"], "protocol": "tcp", "steps": []});
            if let Some(mut way) = way {
                lines.push(String::from("== what the settings on the way say"));
                lines.extend(way.lines.iter().map(|line| line.replace("Whether something listens there is not tested", "The real test above says whether it answers")));
                notes.append(&mut way.notes);
                drawn = way.way;
            }
            if let (Some(step), Some(steps)) = (tested(&lines), drawn["steps"].as_array_mut()) {
                steps.push(step);
            }
        }
        Ok(Found { total: lines.len(), lines, notes, way: drawn, ..Found::default() })
    }

    /// The name or address that the test connects to. The person sees it on the card before it runs.
    async fn host_for(&self, ask: &Value, in_cluster: bool) -> Result<String, String> {
        let text = |key: &str| ask[key].as_str().unwrap_or("");
        let (to, host) = (text("to"), text("host"));
        if !host.is_empty() {
            return Ok(host.to_string());
        }
        if to.contains('.') && !to.starts_with('/') || to.eq_ignore_ascii_case("localhost") || in_cluster && !to.starts_with('/') {
            return Ok(to.to_string());
        }
        let id = the_one(to, self.real_ids(&[to]).await)?;
        let row = self.rows_by_id(std::slice::from_ref(&id), "properties").await?.into_iter().next().unwrap_or_default();
        if let Some(host) = host_of(&row["properties"]) {
            return Ok(host);
        }
        self.address_of(&id).await?.ok_or_else(|| format!("{to} has no name or address that a connection could be opened to"))
    }

    async fn run_command(&self, id: &str, version: &str, body: Value) -> Result<Value, String> {
        let url = format!("{}{id}/runCommand?api-version={version}", self.base);
        let (answer, later) = send_arm_json_later(Method::POST, &url, self.token, Some(body)).await?;
        let Some(later) = later else { return Ok(answer) };
        let url = validate_arm_next_link(&later, self.base.starts_with("http://"))?;
        // The deadline of the read ends this.
        loop {
            tokio::time::sleep(Duration::from_secs(2)).await;
            let (answer, later) = send_arm_json_later(Method::GET, &url, self.token, None).await?;
            // The result of a command in a cluster has its state beside the output.
            match answer["properties"]["provisioningState"].as_str() {
                Some("Succeeded") if answer["properties"]["logs"].is_string() => return Ok(answer),
                Some("Failed" | "Canceled") => return Err(format!("the commands did not run: {}", answer["properties"]["reason"].as_str().unwrap_or("no reason was given"))),
                _ => {}
            }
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

    #[test]
    fn a_cluster_gives_its_output_as_one_text() {
        let answer = json!({"id": "x", "properties": {"provisioningState": "Succeeded", "exitCode": 0, "logs": "== process java\npid 1\n\n"}});
        assert_eq!(output_lines(&answer), ["== process java", "pid 1"]);
        assert!(cluster_not_ready(&json!({"powerState": {"code": "Stopped"}})).unwrap().contains("stopped"));
        assert!(cluster_not_ready(&json!({"apiServerAccessProfile": {"disableRunCommand": true}})).unwrap().contains("switched off"));
        assert_eq!(cluster_not_ready(&json!({"powerState": {"code": "Running"}})), None);
    }

    #[test]
    fn a_test_goes_to_the_name_that_clients_use() {
        assert_eq!(host_of(&json!({"fullyQualifiedDomainName": "db.example.com"})).as_deref(), Some("db.example.com"));
        assert_eq!(host_of(&json!({"vaultUri": "https://kv.example.com/"})).as_deref(), Some("kv.example.com"));
        assert_eq!(host_of(&json!({"serviceBusEndpoint": "https://bus.example.com:443/"})).as_deref(), Some("bus.example.com"));
        assert_eq!(host_of(&json!({"state": "Ready"})), None);
    }

    #[test]
    fn the_test_is_one_step_of_the_way() {
        let of = |line: &str| tested(&[String::from(line)]);
        assert_eq!(of("try 1: connected in 3 ms").unwrap()["is"], "open");
        assert_eq!(of("try 1: no answer in 5 seconds").unwrap(), json!({"of": "real test", "is": "blocked", "names": "0/1"}));
        assert!(of("== up").is_none());
    }

    /// Runs the fixed commands of a look beside programs that say how they were called.
    fn run_with(name: &str, tools: &[(&str, &str)], ask: &Value, java: bool) -> String {
        use std::io::Write;
        use std::process::{Command, Stdio};
        let name = format!("fdai-looks-{}-{name}", std::process::id());
        let folder = std::env::temp_dir().join(&name);
        std::fs::create_dir_all(&folder).unwrap();
        for (tool, text) in tools {
            let path = folder.join(tool);
            std::fs::write(&path, format!("#!/bin/sh\n{text}\n")).unwrap();
            std::fs::set_permissions(&path, std::os::unix::fs::PermissionsExt::from_mode(0o755)).unwrap();
        }
        let mut ask = ask.clone();
        let mut process = java.then(|| {
            std::fs::copy("/bin/sleep", folder.join("java")).unwrap();
            ask["service"] = json!(name);
            Command::new(folder.join("java")).arg("30").spawn().unwrap()
        });
        let path = format!("{}:/usr/bin:/bin", folder.display());
        let mut shell = Command::new("sh").env("PATH", path).env_remove("JAVA_HOME").stdin(Stdio::piped()).stdout(Stdio::piped()).spawn().unwrap();
        shell.stdin.take().unwrap().write_all(inside_looks::commands("vm", false, &ask).as_bytes()).unwrap();
        let out = shell.wait_with_output().unwrap();
        if let Some(process) = &mut process {
            process.kill().unwrap();
            process.wait().unwrap();
        }
        std::fs::remove_dir_all(&folder).unwrap();
        String::from_utf8_lossy(&out.stdout).to_string()
    }

    #[test]
    fn packets_of_other_programs_never_show_what_they_hold() {
        let ask = inside_looks::checked(&json!({"look": "reach", "to": "127.0.0.1", "port": 80})).unwrap();
        let ask = json!({"look": "reach", "host": "127.0.0.1", "port": ask["port"]});
        let caught = r#"echo "$*" | grep -q 'tcp-syn|tcp-rst|tcp-fin' || echo "every packet"
echo '12:00:00.000001 eth0 Out IP 10.0.0.1.5000 > 10.0.0.2.80: Flags [FP.], seq 1:90, ack 1, win 64, options [nop,nop,TS val 1 ecr 2], length 89: HTTP: GET /?token=MARKER HTTP/1.1'"#;
        let out = run_with("packets", &[("id", "echo 0"), ("tcpdump", caught)], &ask, false);
        assert!(out.contains("Flags [FP.]") && out.contains("length 89\n"), "{out}");
        assert!(!out.contains("MARKER") && !out.contains("every packet"), "{out}");
    }

    #[test]
    fn a_java_tool_runs_as_the_user_of_the_process_or_not_at_all() {
        let ask = json!({"look": "memory"});
        let run = |name: &str, user: &str, switch: &str| {
            run_with(name, &[("id", user), ("jcmd", "echo head; echo RAN"), ("jstat", "echo RAN"), ("setpriv", switch)], &ask, true)
        };
        let own = run("own", "exec /usr/bin/id -u", "exit 1");
        assert!(own.contains("RAN"), "{own}");
        let refused = run("refused", "echo 4242", "exit 1");
        assert!(!refused.contains("RAN") && refused.contains("cannot run its tools as that user"), "{refused}");
        let switch = r#"case "$*" in *--no-new-privs*) while [ "$1" != --no-new-privs ]; do shift; done; shift; "$@";; esac"#;
        let switched = run("switched", "echo 4242", switch);
        assert!(switched.contains("RAN"), "{switched}");
    }
}
