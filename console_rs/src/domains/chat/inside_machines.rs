// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

//! The machines and pods in which the person let the fixed read-only commands run for one question. The person saw
//! the commands on the card under the answer before. Core holds the commands, so nothing else can be sent here.

use super::*;
use fdai_domain_core::conversation_grounding::inside_looks::checked;

const MOST: usize = 2;

/// The machines of a request that the card of the Console wrote.
pub(super) fn agreed(body: &Value) -> Vec<Value> {
    let is_machine = |id: &str| {
        let parts: Vec<&str> = id.split('/').collect();
        let is = |space: &str, kind: &str| parts[6].eq_ignore_ascii_case(space) && parts[7].eq_ignore_ascii_case(kind);
        parts.len() == 9 && id.to_ascii_lowercase().starts_with("/subscriptions/") && (is("Microsoft.Compute", "virtualMachines") || is("Microsoft.ContainerService", "managedClusters"))
            && id.chars().all(|c| c.is_ascii_alphanumeric() || "/-_.()".contains(c))
    };
    body["agreed_inside"].as_array().into_iter().flatten().filter_map(|one| {
        let target = one["target"].as_str().filter(|target| is_machine(target))?;
        let mut own = checked(one).ok()?;
        own["target"] = json!(target);
        Some(own)
    }).take(MOST).collect()
}

pub(super) fn ids(agreed: &[Value]) -> Vec<&Value> {
    agreed.iter().map(|one| &one["target"]).collect()
}

/// What the person agreed to is read first, also when the model would take another way this time.
pub(super) fn first(agreed: &[Value], reads: Vec<Value>, english: bool) -> Vec<Value> {
    let name = |one: &Value| one["target"].as_str().unwrap_or("").rsplit('/').next().unwrap_or("").to_string();
    let own = agreed.iter().map(|one| {
        let title = if english { format!("Inside {}", name(one)) } else { format!("{} 안쪽 상태", name(one)) };
        let mut read = one.clone();
        read["kind"] = json!("inside");
        read["title"] = json!(title);
        read
    });
    let is_same = |read: &Value| read["kind"] == "inside" && agreed.iter().any(|one| name(one).eq_ignore_ascii_case(&name(read)));
    own.chain(reads.into_iter().filter(|read| !is_same(read))).take(fdai_domain_core::conversation_grounding::azure_reads::MAX_READS).collect()
}

/// The yes counted for the shown commands once, so a later step does not run them again with another service.
pub(super) fn without_another_run(agreed: &[Value], reads: Vec<Value>) -> Vec<Value> {
    let name = |one: &Value| one["target"].as_str().unwrap_or("").rsplit('/').next().unwrap_or("").to_ascii_lowercase();
    reads.into_iter().filter(|read| read["kind"] != "inside" || !agreed.iter().any(|one| name(one) == name(read))).collect()
}

/// A look inside that the person did not agree to. Core only names the exact commands for it, and runs none.
pub(super) fn is_offer(agreed: &[Value], read: &Value) -> bool {
    read["kind"] == "inside" && !agreed.iter().any(|one| last_part(one) == last_part(read))
}

fn last_part(one: &Value) -> String {
    one["target"].as_str().unwrap_or("").rsplit('/').next().unwrap_or("").to_ascii_lowercase()
}

/// One offer for each machine or pod is enough, also when the model asks for it again with another look.
pub(super) fn offer_once(agreed: &[Value], offered: &mut Vec<String>, reads: &mut Vec<Value>) {
    reads.retain(|read| {
        let place = format!("{}/{}", last_part(read), read["pod"].as_str().unwrap_or(""));
        let new = !is_offer(agreed, read) || !offered.contains(&place);
        if new && is_offer(agreed, read) {
            offered.push(place);
        }
        new
    });
}

/// What the models read about an offer, so that they neither repeat it nor take it for a failure.
pub(super) fn offer_text(step: usize, read: &Value) -> String {
    format!(
        "## step {step}: inside {}\nNot read and not failed. The card under the answer offers the person to run the exact commands there once. Do not ask for it again. Judge from what Azure shows, and say in one line what the look inside would settle.\n",
        last_part(read)
    )
}

pub(super) fn runs(agreed: &[Value], reads: &[Value]) -> bool {
    !agreed.is_empty() && reads.iter().any(|read| read["kind"] == "inside")
}

/// Who let the commands run where, before they run and after. What came back is not kept here.
pub(super) async fn record(state: &AppState, req: &ParsedStreamRequest, answer: Option<&Value>) -> bool {
    let person = match req.viewer.owner_id() {
        "" => "local-console",
        owner => owner,
    };
    let phase = if answer.is_some() { "ended" } else { "sending" };
    let outcomes: Vec<&str> = answer.and_then(|a| a["results"].as_array()).into_iter().flatten().filter(|r| r["kind"] == "inside").map(|r| if r["ok"] == true { "read" } else { "not_read" }).collect();
    let record = json!({"asked_by": person, "request_id": req.request_id, "at": now_utc_iso(), "machines": req.agreed_inside, "phase": phase, "outcomes": outcomes}).to_string();
    let key = format!("chat:inside-read:{}", req.request_id);
    let saved = state.db.execute_audited_kv_mutation(&key, &record, person, &format!("chat_inside_read_{phase}"), &format!("{}-inside-{phase}", req.request_id)).await;
    if let Err(why) = &saved {
        eprintln!("chat evidence: the record of commands inside a machine was not kept: {why}");
    }
    saved.is_ok()
}

#[cfg(test)]
mod tests {
    use super::*;

    const VM: &str = "/subscriptions/00000000-0000-0000-0000-000000000001/resourceGroups/rg-a/providers/Microsoft.Compute/virtualMachines/vm-a";

    #[test]
    fn a_look_inside_without_a_yes_is_offered_once() {
        let inside = |target: &str, look: &str| json!({"kind": "inside", "target": target, "look": look});
        let mut offered = Vec::new();
        let mut reads = vec![inside("vm-b", "cpu"), inside(VM, "state"), json!({"kind": "metrics"})];
        let agreed = [json!({"target": VM})];
        offer_once(&agreed, &mut offered, &mut reads);
        assert_eq!((reads.len(), offered.len()), (3, 1));
        assert!(is_offer(&agreed, &reads[0]) && !is_offer(&agreed, &reads[1]) && !is_offer(&agreed, &reads[2]));
        let mut later = vec![inside("VM-B", "memory"), inside("vm-c", "cpu")];
        offer_once(&agreed, &mut offered, &mut later);
        assert_eq!(later, [inside("vm-c", "cpu")]);
        let said = offer_text(2, &later[0]);
        assert!(said.contains("inside vm-c") && !said.contains("FAILED"));
    }

    #[test]
    fn only_a_virtual_machine_and_a_plain_service_can_be_agreed_to() {
        let of = |target: &str, service: &str| agreed(&json!({"agreed_inside": [{"target": target, "service": service}]}));
        assert_eq!(of(VM, "nginx"), [json!({"target": VM, "service": "nginx", "look": "state"})]);
        assert!(of(VM, "a; reboot").is_empty(), "nothing else runs than what was shown");
        let cluster = VM.replace("Microsoft.Compute/virtualMachines", "Microsoft.ContainerService/managedClusters");
        let pod = agreed(&json!({"agreed_inside": [{"target": cluster, "look": "cpu", "pod": "web-1", "namespace": "shop"}]}));
        assert_eq!((&pod[0]["pod"], &pod[0]["look"]), (&json!("web-1"), &json!("cpu")));
        assert!(of(&VM.replace("Microsoft.Compute/virtualMachines", "Microsoft.Web/sites"), "").is_empty());
        assert!(of("vm-a", "").is_empty() && of(&format!("{VM}/runCommands/x"), "").is_empty() && of(&format!("{VM}?x=1"), "").is_empty());
        assert!(agreed(&json!({})).is_empty());
    }

    #[test]
    fn what_was_agreed_to_is_read_first_and_once() {
        let agreed = [json!({"target": VM, "service": ""})];
        let reads = first(&agreed, vec![json!({"kind": "inside", "target": "VM-A"}), json!({"kind": "boot", "target": "vm-a"})], false);
        assert_eq!(reads.iter().map(|r| r["kind"].as_str().unwrap_or("")).collect::<Vec<_>>(), ["inside", "boot"]);
        assert!(reads[0]["title"] == "vm-a 안쪽 상태" && runs(&agreed, &reads) && !runs(&[], &reads));
        let later = without_another_run(&agreed, vec![json!({"kind": "inside", "target": "VM-A", "service": "sshd"}), json!({"kind": "inside", "target": "vm-b"}), json!({"kind": "boot", "target": "vm-a"})]);
        assert_eq!(later.iter().map(|r| r["target"].as_str().unwrap_or("")).collect::<Vec<_>>(), ["vm-b", "vm-a"]);
    }
}
