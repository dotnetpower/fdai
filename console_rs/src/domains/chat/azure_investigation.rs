// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

//! Looks into the live Azure step by step for one question, as an engineer would. The model proposes the
//! next reads after it saw the results so far. Core checks each read and makes it with its reader
//! identity. The results become records of the answer, next to what was read from the database.

use super::application_log_lines::ask_core;
use super::planned_evidence::{asked_in_english, clean_line, iso_dates, planned_payload, post_to_operator, records_step, show_words, sound_lines, PlannedEvidence, PriorTurns};
use super::*;
use crate::repos::chat::LookupResult;
use fdai_domain_core::conversation_grounding::azure_reads::{asked_part, MAX_STEPS};
use fdai_domain_core::conversation_grounding::code_reads::{is_code_read, CodeRepository};
use fdai_domain_core::conversation_grounding::evidence_plan::EvidenceLookup;

pub(super) const SOURCE: &str = "azure";
/// No new step starts after this time. A step takes 5 to 20 seconds, and the answer still has to be written.
const LAST_START: Duration = Duration::from_secs(50);
/// What the model sees of one stored record. It has to see that the record answers the question.
const RECORD_CHARS: usize = 7_000;
/// What the model sees of all results when it proposes the next step.
const RESULTS_CHARS: usize = 28_000;
const RESULT_CHARS: usize = 7_000;
const OLD_RESULT_CHARS: usize = 600;
const PROPOSAL_DEADLINE: Duration = Duration::from_secs(40);
/// The comparison of the rights of FDAI reads the database only.
pub(super) const RIGHTS_DEADLINE: Duration = Duration::from_secs(8);
/// The verdict over all results takes longer than the choice of a read.
const JUDGE_DEADLINE: Duration = Duration::from_secs(60);
/// Points that are shown while the answer is written.
const POINTS_SHOWN: usize = 3;

/// How an answer is written that rests on a look into Azure. It widens the rules for records.
pub(super) const RULES: &str = "\
[HOW TO ANSWER AFTER A LOOK INTO AZURE]\n\
FDAI answered from its stored records first and read Azure live only for what they do not hold. Work like the most experienced engineer of the team: judge, do not only report. These rules go before every general rule about length and style: here a full answer is wanted, not three to five points.\n\
- A live read is newer than the stored records. Where they differ, only the live read is right: do not mention the old value. Everything else comes from the stored records, and the answer says once when they were observed.\n\
- Only when the operator asks for one fact or says that it shall be short, answer in a few lines. A summary of errors, changes or a period is no short answer: it needs the likely cause of the largest items and what to do.\n\
- The first sentence is the conclusion: yes or no, the number, the cause, or that the claim of the question is not true. When the question states a symptom, such as slow, down or expensive, say first whether the measurements show it, and judge the size of the values: 40 ms is not slow. When the cause is not proven, say what is ruled out and which cause is the most likely one.\n\
- What a complete read does not list does not exist: say so plainly. A VM that is missing from all protected items has no backup. Only a read that says it is not complete leaves a doubt.\n\
- Conclude from what is seen, as an engineer does: an application that gets an error from inside a database has reached that database, and requests that were answered prove that the way is open. Say yes or no with that evidence, and not that it cannot be known because nobody ran a test.\n\
- Then the findings that carry it, the most serious first, each with its evidence: exact name, value and time. Use a table when three or more things share the same fields. Leave out what does not matter for the question.\n\
- Judge each finding: how risky, what it affects, whether it is intended, and whether it is safe to change. Say what a judgement rests on. Something that explains itself, such as the disk of a VM that is switched off, is no finding.\n\
- Use what was read: each group of errors with its number, first and last time and whether it still goes on; each holder of a right with a verdict of its own. A finding without its time, its cause or the next step is half an answer.\n\
- Do not take the conclusion back in the next sentence. What is left open is named once, at the end.\n\
- Then what to do, in order. Every step that is done with Azure has its exact az command in a code block, with the real names from the records and the values that you propose. Angle brackets stand only for a name or a secret that the person has to choose. An answer about a plan, a change, a repair or a check without commands is incomplete. For a change also what it affects, how to check it afterwards and how to undo it. Chat ran none of it, so never write as if it was done.\n\
- Write for a colleague who has to act. State your confidence at most once and only when it is not high. Do not describe the records or how they were read, do not repeat a missing item, and do not add to a fact that it proves nothing else.\n\
- For a plan or a deployment: what exists now, the decisions that are needed first, then numbered stages with commands from the preparation over the check to the rollback, made for the real networks, names and free addresses of the records. Every stage that creates or changes something holds the complete command for it, with all of its options filled in, not only commands that look. A part that is put in front of a system forwards to the application that serves its users, at the port of its ingress (443 for a container app) and not at the port inside the container.\n\
- When something shall be created, started or changed, always show the complete proposal with its command, also when a permission or a check is still open: say next to it what is open and who settles it. A policy, an approval or a schedule that is not known yet is no reason to hold a command back. That FDAI itself cannot carry it out is one sentence, and never a reason to leave out how it is done. Do not recite the safeguards of FDAI (stop condition, lock, key, audit): say only which approval this change needs.\n\
- Propose a value for every decision, with its reason in a few words: size, SKU, redundancy, address range out of the free ones, access, protocol. Write that value into the command, such as --sku Standard_LRS, and never <sku>. The person then only corrects what does not fit. Never say only that a value has to be decided.\n\
- Among changes and faults, what is still in effect comes first: something that is switched off, removed or cut right now matters more than something that was put back.\n\
- For a runbook, a query, an alert rule, a template or a diagram: write the complete one in the answer, in code blocks, made for this environment, with the az commands that put it in place, and only with ways that work here: a VM without a public address is reached with az vm run-command invoke, not with SSH. Draw a diagram as a ```mermaid block that starts with flowchart LR, with short quoted labels and no styles. A box around parts stands for the resource group or network that they really are in. Show the way in, who calls whom, where data is kept, and the way out.\n\
- Name in at most two lines at the end what was not checked, but only what could change the conclusion. Leave it out when nothing does. A read that failed is not zero. Do not mention that chat only reads, or that no document was uploaded, unless the question is about it.\n\
- End with one short offer or the one decision that you need.\n\
- General engineering knowledge is welcome for explanations, causes, commands and good practice. Say it as general knowledge. Names, values, times and states of this environment come only from the records.\n\
- A new thing that a plan creates has no name yet. Write it as a placeholder in angle brackets, such as <new-gateway-name>, and never invent a name for it.\n\
- Give the answer in the form that was asked: every holder for who, every family or service with its own verdict, a row for each hour for a course over time. Say what is left out of a comparison.\n\
- The first sentence and the details say the same. When the setting itself contradicts a first hit, the setting is right and the hit is dropped, not reported.\n\
- When a symptom was not measured, that is the conclusion. An error that has no proven link to it is a side finding and never the headline.\n\
- A switch is on only when its value says so. When the value is missing, the default holds, such as no purge protection.\n\
- When a part on which others depend is off or cut, and their failures fit to it in time, name it as the most likely cause, for example applications that cannot get tokens or secrets while their default route ends at a VM that is switched off. Give the command that repairs it. A private endpoint only carries the data of its service: the token for it still comes from the login service over the way out. Symptoms that this explains are one cause and not rivals of it.\n\
- For every change say the present values of what changes and of what bounds it (minimum and maximum, CPU, memory, size, mode), and its side effects, such as a new revision, or a minimum that then equals the maximum so that nothing is left to grow. Say how to go back, and what cannot be undone or can only be set at creation.\n\
- For a ranking say how many were compared, and give the amount as well as the share of the limit when both were read, because the largest amount and the fullest one are often different things.\n\
- When the answer is that there is none, say how many of each kind were checked. For values over time, give the rows in the order of time without gaps, also the latest ones, with the number of requests beside a response time: a value from almost no traffic proves little.\n\
- For a review of an environment, go through all five pillars of the Well-Architected Framework by name: reliability, security, cost, operations, performance. Say for each what was found, then give one order of repair for all.\n\
- For a list of checks, put the command or the query next to each check.\n";

/// Goes with every answer that may show commands, also with one that rests on records alone.
pub(super) const COMMANDS: &str = "\
[COMMANDS THAT ARE OFTEN WRITTEN WRONGLY]\n\
Use only commands and options that you are sure of. A command that fails is worse than none.\n\
- Container apps: shares of traffic between revisions need the multiple revision mode. In single mode go back with az containerapp revision copy --from-revision <old revision>, which makes a new revision from the old one, or first az containerapp revision set-mode --mode multiple. Say which mode the app has. external=true in an environment with internal=true means that the application is reached from the virtual network and from networks that are connected to it, and not from the Internet. external=false means only from inside the environment. Secrets and the database keep their present state when a revision goes back.\n\
- Logs of container apps in KQL: ContainerAppSystemLogs_CL has ContainerAppName_s, RevisionName_s, Type_s, Reason_s (the name of the event, such as a failed probe or a failed pull), Log_s (its text) and Count_d. ContainerAppConsoleLogs_CL has ContainerAppName_s, RevisionName_s, ContainerName_s, Stream_s and Log_s. Filter an event by Reason_s.\n\
- An activity log alert takes one operation for each rule in the portal and in az monitor activity-log alert create, because its conditions must all be true. Two operations need two rules. An alert also needs its planned noise named: what stops or changes on a schedule and would set it off.\n\
- az monitor metrics alert create: --condition \"avg <metric> > <value>\" with --window-size, --evaluation-frequency, --scopes and --action. The threshold has the unit of the metric: UsageNanoCores counts nanocores (0.5 CPU = 500000000), CpuPercentage counts percent.\n\
- az monitor scheduled-query create: --condition \"count 'Q' > 0\" with --condition-query Q=\"<KQL>\", --scopes with the full id of the workspace, --evaluation-frequency, --window-size, --action-groups. It has no --enabled, and --query only filters the output of az.\n\
- az network application-gateway create: always --priority, and with WAF_v2 also --waf-policy, which is created before with az network application-gateway waf-policy create. A listener on 443 needs --cert-file and --cert-password, or --key-vault-secret-id with an identity. Never put a system on the Internet over HTTP or without a WAF: when there is no certificate yet, the plan has a stage that imports or creates it, such as with az keyvault certificate import. A backend that serves by host name needs the host name in the HTTP settings and in the probe. Check with az network application-gateway show-backend-health.\n\
- OS disk: the VM has to be deallocated before az disk update --size-gb and started after it, then the partition and the file system are grown inside, such as with growpart and resize2fs or xfs_growfs. A disk never gets smaller again.\n\
- NSG: az network nic list-effective-nsg shows what applies. Rules go by priority, 100 is the first possible one, so nothing can stand before a deny rule at 100: that rule has to get a higher number first. Azure Bastion or az vm run-command invoke are ways in without opening SSH to the Internet.\n\
- az monitor activity-log list returns only 50 events unless --max-events says more.\n\
- Infrastructure encryption of a storage account can only be set when it is created. az role assignment list takes --all or --scope, not both. vCPU of Spot VMs count in their own quota for all families together.\n";

/// The kinds of records that come from Azure, so Azure can fill in what they do not hold.
pub(super) fn is_from_azure(source: &str) -> bool {
    matches!(source, "resource" | "relation" | "change" | "metric" | "forecast" | "log" | "health" | "cost")
}

fn is_unread(record: &LookupResult) -> bool {
    record.total.is_none() && !record.before_records && (is_from_azure(&record.source) || record.source == "access")
}

/// Whether a stored record leaves its lookup without an answer: it could not be read, the named resource
/// is not in the ontology, or the value, setting or split of a cost was never collected. The age of a record is no reason: the
/// answer says when it was observed.
pub(super) fn leaves_open(lookup: &EvidenceLookup, record: &LookupResult) -> bool {
    let never_seen = record.total == Some(0)
        && match record.source.as_str() {
            "resource" | "access" => !lookup.names.is_empty(),
            "metric" | "forecast" => record.observed_at.is_empty(),
            "cost" => true,
            _ => false,
        };
    record.source == lookup.source && (is_unread(record) || never_seen || record.settings_unheld || lacks_its_metric(lookup))
}

/// The question asks for a measured value of a named resource that FDAI does not collect. Other values of the resource
/// answer nothing, and Azure often has the asked one.
pub(super) fn lacks_its_metric(lookup: &EvidenceLookup) -> bool {
    matches!(lookup.source.as_str(), "metric" | "forecast") && !lookup.names.is_empty() && lookup.metrics.is_empty()
        && lookup.unmatched.iter().any(|word| !word.starts_with("period ") && !word.starts_with("subscription "))
}

/// What was read live after all stands for the stored record that could not be read.
fn drop_unread(results: &mut Vec<LookupResult>) {
    if results.iter().any(|r| r.source == SOURCE) {
        results.retain(|r| !is_unread(r));
    }
}

/// The model puts a query right that Azure did not understand, so that is no fault of the service.
fn log_failed_read(kind: &str, why: &str) {
    let why = why.chars().take(200).collect::<String>().replace(['\n', '\r'], " ");
    if kind == "query" && why.starts_with("http 400") || kind == "graph" && why.starts_with("the query is not valid") {
        let line = format!("a query of the AI was not valid: {why}");
        std::eprintln!("chat evidence: {line}");
        fdai_http_runtime::service_log::record(fdai_http_runtime::service_log::Level::Warning, "chat evidence", &line);
    } else {
        eprintln!("chat evidence: a live read of kind {kind} failed: {why}");
    }
}

fn text<'a>(value: &'a Value, key: &str) -> &'a str {
    value[key].as_str().unwrap_or("")
}

/// `2026-12-28T01:02:03Z` inside a text as `2026-12-28 10:02:03 KST`, so that nobody has to count hours.
pub(super) fn korean_times(line: &str) -> String {
    let (mut out, mut rest) = (String::with_capacity(line.len()), line);
    while let Some(at) = rest.find("T") {
        let stamp = at.checked_sub(10).and_then(|from| {
            let tail = rest.get(from..)?;
            let end = tail.find('Z')?;
            let stamp = tail.get(..=end)?;
            let plain = (17..=30).contains(&stamp.len()) && stamp[..end].chars().all(|c| c.is_ascii_digit() || "-T:.".contains(c));
            plain.then(|| (from, from + end + 1, stamp))
        });
        let read = stamp.and_then(|(from, to, stamp)| {
            // `…T01:02Z` of a metric has no seconds.
            let whole = if stamp.len() == 17 { stamp.replace('Z', ":00Z") } else { stamp.to_string() };
            let seen = crate::repos::chat::format_iso_utc_to_kst_en(&whole);
            seen.ends_with("KST").then_some((from, to, seen))
        });
        match read {
            Some((from, to, seen)) => {
                out.push_str(&rest[..from]);
                out.push_str(&seen);
                rest = &rest[to..];
            }
            None => {
                out.push_str(&rest[..=at]);
                rest = &rest[at + 1..];
            }
        }
    }
    out + rest
}

/// The same for a line of the model, which now and then writes a Korean time as if it were UTC. `seen` holds
/// what it read: a clock time that stands there as Korean time already is one.
fn korean_times_of_model(line: &str, seen: &str) -> String {
    let (mut out, mut rest) = (String::with_capacity(line.len()), line);
    while let Some(end) = rest.find('Z') {
        let (head, tail) = (&rest[..end], &rest[end + 1..]);
        let plain = end.checked_sub(19).and_then(|from| head.get(from..)).map(|stamp| stamp.replacen('T', " ", 1) + " KST");
        match plain {
            Some(plain) if seen.contains(&plain) && !seen.contains(&korean_times(&format!("{}Z", &head[end - 19..]))) => {
                out.push_str(&head[..end - 19]);
                out.push_str(&plain);
            }
            _ => {
                out.push_str(head);
                out.push('Z');
            }
        }
        rest = tail;
    }
    korean_times(&(out + rest))
}

/// All that was read so far, with every time as `2026-12-28 10:02:03 KST`.
fn seen_text(planned: &PlannedEvidence) -> String {
    iso_dates(&planned.results.iter().flat_map(|r| r.lines.iter().map(String::as_str).chain([r.what.as_str()])).collect::<Vec<_>>().join("\n"))
}

/// Resource Graph lacks most parts of a resource. A search that finds none of them has measured nothing.
fn without_false_zero(read: &Value, found: &Value) -> Value {
    let mut found = found.clone();
    let empty = found["ok"] == true && found["lines"].as_array().is_none_or(Vec::is_empty);
    if let Some(part) = asked_part(text(read, "query")).filter(|_| empty && text(read, "kind") == "graph") {
        found["ok"] = json!(false);
        found["error"] = json!(format!("Resource Graph mostly does not hold {part}, so that nothing was found is no zero: whether one exists is unknown. Read it with kind get, at the address of the resource itself"));
    }
    found
}

/// One read as a record of the answer.
fn record_of(found: &Value, read_at: &str) -> LookupResult {
    let raw: Vec<&str> = found["lines"].as_array().into_iter().flatten().filter_map(Value::as_str).collect();
    let mut lines: Vec<String> = raw.iter().map(|line| korean_times(line)).collect();
    if !text(found, "note").is_empty() {
        lines.push(format!("Not complete: {}", korean_times(text(found, "note"))));
    }
    if raw.is_empty() {
        lines.insert(0, String::from("Nothing matched. This was measured in Azure just now."));
    }
    LookupResult {
        source: String::from(SOURCE),
        what: text(found, "title").to_string(),
        total: found["total"].as_i64(),
        listed: raw.len(),
        lines,
        series: found["series"].as_array().into_iter().flatten().map(series_of).collect(),
        way: found["way"].clone(),
        observed_at: read_at.to_string(),
        ..LookupResult::default()
    }
}

/// The values of one line of the chart under the answer.
pub(super) fn series_of(one: &Value) -> crate::repos::chat::LookupSeries {
    crate::repos::chat::LookupSeries {
        resource: text(one, "resource").to_string(),
        metric: text(one, "metric").to_string(),
        unit: text(one, "unit").to_string(),
        of: one["of"].as_u64().and_then(|n| usize::try_from(n).ok()).unwrap_or(0),
        points: one["points"].as_array().into_iter().flatten().filter_map(|p| Some((p[0].as_str()?.to_string(), p[1].as_f64()?))).collect(),
    }
}

/// The same read for the model that proposes the next ones: with its request, so that it can correct it.
fn result_text(step: usize, read: &Value, found: &Value) -> String {
    let mut asked = read.clone();
    if let Some(fields) = asked.as_object_mut() {
        fields.remove("title");
    }
    let mut room = RESULT_CHARS;
    let all = found["lines"].as_array().map(Vec::as_slice).unwrap_or_default();
    let mut lines: Vec<&str> = Vec::new();
    for line in all.iter().filter_map(Value::as_str) {
        room = room.saturating_sub(line.chars().count());
        if room == 0 {
            lines.push("(more lines are left out here, the answer has them)");
            break;
        }
        lines.push(line);
    }
    let body = if found["ok"] == true {
        let note = text(found, "note");
        if lines.is_empty() && matches!(text(read, "kind"), "graph" | "group") {
            // Costs and logs outlive a resource. Without this the model looks for it again and again.
            lines.push("Nothing matched, which is a complete answer. A resource with this name that costs, logs or the activity log still show was deleted since. Do not look for it again with other filters.");
        }
        format!("total {}\n{}{}", found["total"], lines.join("\n"), if note.is_empty() { String::new() } else { format!("\nnote: {note}") })
    } else {
        format!("FAILED: {}", text(found, "error"))
    };
    format!("## step {step}: {}\n{asked}\n{body}\n", text(found, "title"))
}

/// All results for the next step. The newest ones stay whole, older ones shrink to their first lines.
fn within_limit(results: &[String]) -> String {
    let mut left = RESULTS_CHARS;
    let mut kept: Vec<String> = Vec::new();
    for result in results.iter().rev() {
        let size = result.chars().count();
        let room = if size <= left { size } else { OLD_RESULT_CHARS };
        left = left.saturating_sub(room);
        let mut text: String = result.chars().take(room).collect();
        if room < size {
            text.push_str("\n(shortened here, the answer has all of it)\n");
        }
        kept.push(text);
    }
    kept.reverse();
    kept.concat()
}

pub(super) fn add_usage(sum: &mut Option<Value>, more: &Value) {
    let Some(more) = more.as_object() else { return };
    let sum = sum.get_or_insert_with(|| json!({}));
    for (key, value) in more {
        let both = sum[key].as_u64().unwrap_or(0) + value.as_u64().unwrap_or(0);
        sum[key] = json!(both);
    }
}

/// Reads until the model has what it needs, or the time is over. The first step sees the stored records and
/// reads nothing when they answer the question. A look that could not start says so. Returns whether the
/// question asks only for what the records show directly.
async fn investigate(
    state: &AppState,
    auth: &SafeAuthHeaders,
    req: &ParsedStreamRequest,
    history: &str,
    planned: &mut PlannedEvidence,
    progress: Option<&tokio::sync::mpsc::Sender<Event>>,
) -> bool {
    let english = asked_in_english(req);
    let started = Instant::now();
    let place = chat_scope::live_place(&planned.scope.live);
    let of_place = |reads: Vec<Value>| json!({"reads": reads, "subscriptions": place["subscriptions"], "groups": place["groups"], "inside": inside_machines::ids(&req.agreed_inside)});
    let opened = ask_core(state, auth, "/internal/azure/read", &of_place(Vec::new())).await;
    let Some(scope) = opened.map(|answer| answer["scope"].clone()).filter(|scope| scope.as_array().is_some_and(|s| !s.is_empty())) else {
        planned.gaps.push(String::from("Azure could not be read live just now, so only the stored records below were used"));
        return false;
    };
    // What the database already said saves reads.
    let (saved, _) = saved_queries::of_question(state, &req.raw_prompt).await;
    // The steps of the team stand first, where no long list cuts them off.
    let (steps, stored): (Vec<&LookupResult>, Vec<&LookupResult>) = planned.results.iter().partition(|r| r.source == procedures::SOURCE);
    let ordered = [steps, stored].concat();
    let records = [saved, clean_line(&planned.scope.rules)].into_iter().chain(ordered.into_iter().map(|r| r.evidence(RECORD_CHARS))).collect::<Vec<_>>().join("\n");
    let mut results: Vec<String> = Vec::new();
    let mut refusals: Vec<String> = Vec::new();
    let mut never_corrected = false;
    let mut asked: Vec<Value> = Vec::new();
    let mut again: Vec<Value> = Vec::new();
    let mut failed: Vec<(Value, String)> = Vec::new();
    // Machines and pods whose inside the card under the answer offers to read.
    let mut offered: Vec<String> = Vec::new();
    let mut refused_rights: Vec<Value> = Vec::new();
    planned.access.lent_by_other = auth.lent_by_other;
    let repositories = crate::repos::repository_documents::code::readable(&state.db).await;
    let mut read_at = String::new();
    let mut code_read = false;
    let mut fact = false;
    let mut why = Value::Null;
    // What still was open when the look ended, and whether the model itself ended it.
    let mut missing = String::new();
    let mut ended = "the number of steps was used up, and nobody looked at the results of the last one";
    let mut cut = false;
    let gaps_before = planned.gaps.len();
    for step in 1..=MAX_STEPS {
        if started.elapsed() > LAST_START {
            ended = "the look into Azure ended because of its time limit";
            planned.gaps.push(String::from(ended));
            break;
        }
        steering::take_up(state, req, planned, progress).await;
        let question = steering::question_with(&req.raw_prompt, &planned.added);
        let ask = json!({
            "question": question, "history": history, "records": records, "results": within_limit(&[&results[..], &refusals[..]].concat()), "scope": scope,
            "now": now_utc_iso(), "steps_left": MAX_STEPS - step, "repositories": repositories.iter().map(CodeRepository::to_json).collect::<Vec<_>>(),
        });
        let next = post_to_operator(&state.upstream, auth, "/chat/next-reads", &ask, PROPOSAL_DEADLINE).await;
        let Some(next) = next.filter(|next| next["available"] == true) else {
            ended = "the look into Azure ended early, because the model gave no next step";
            planned.gaps.push(String::from(ended));
            break;
        };
        add_usage(&mut planned.usage, &next["usage"]);
        why = next["why"].clone();
        missing = text(&next, "missing").to_string();
        if !read_at.is_empty() || code_read {
            let settled = sound_words(req, planned, &[text(&next, "settled").to_string()]);
            if let Some(tx) = progress {
                show_words(&settled, true, tx).await;
            }
            // Kept for the case that the connection to the model breaks before anything is weighed or written.
            if !settled.is_empty() {
                planned.sound_points = settled;
            }
        }
        // Only the next step needs them, to put the read right. The answer is about Azure, not about this.
        refusals.clear();
        for refused in next["refused"].as_array().into_iter().flatten() {
            eprintln!("chat evidence: a live read was refused: {}", text(refused, "why").chars().take(200).collect::<String>().replace(['\n', '\r'], " "));
            refusals.push(format!("## step {step}: refused before it was read\n{}\nREFUSED: {}\n", text(refused, "read"), text(refused, "why")));
        }
        let mut reads = next["reads"].as_array().cloned().unwrap_or_default();
        if step == 1 {
            reads = inside_machines::first(&req.agreed_inside, reads, english);
        } else {
            reads = inside_machines::without_another_run(&req.agreed_inside, reads);
        }
        reads.retain(|read| {
            let plain = without_title(read);
            let new = !asked.contains(&plain);
            if new {
                asked.push(plain);
            }
            new
        });
        inside_machines::offer_once(&req.agreed_inside, &mut offered, &mut reads);
        if reads.is_empty() {
            // Only refused reads: the model sees the reasons and proposes again.
            never_corrected = !refusals.is_empty();
            if never_corrected {
                continue;
            }
            // The model is done with the question as it was. Words that came in since then turn it once more.
            if step < MAX_STEPS && steering::take_up(state, req, planned, progress).await {
                continue;
            }
            planned.points = points_of(&next, planned);
            fact = next["fact"] == true && !planned.points.is_empty();
            planned.gaps.extend(next["gaps"].as_array().into_iter().flatten().filter_map(Value::as_str).map(String::from));
            ended = "";
            break;
        }
        never_corrected = false;
        let is_offer = |read: &Value| inside_machines::is_offer(&req.agreed_inside, read);
        let only_offers = reads.iter().all(is_offer);
        if let Some(tx) = progress.filter(|_| !only_offers) {
            let titles = reads.iter().filter(|read| !is_offer(read)).map(|read| text(read, "title")).collect::<Vec<_>>().join(", ");
            let (ko, en) = match (reads.iter().any(is_code_read), reads.iter().all(is_code_read)) {
                (_, true) => ("코드 저장소", "Code"),
                (true, _) => ("Azure와 코드 저장소", "Azure and code"),
                _ => ("Azure", "Azure"),
            };
            let label = if english { format!("{en}, step {step}: {titles}") } else { format!("{ko} 확인 {step}단계: {titles}") };
            let _ = tx.send(make_sse_event("status", &json!({ "label": label }))).await;
        }
        let runs_inside = inside_machines::runs(&req.agreed_inside, &reads);
        // Without a record of who let them run, no command runs.
        if runs_inside && !inside_machines::record(state, req, None).await {
            ended = "the commands inside the machine did not run, because the record of it could not be kept";
            planned.gaps.push(String::from(ended));
            break;
        }
        let answer = code_of_repositories::read_step(state, auth, &reads, of_place).await;
        if runs_inside {
            inside_machines::record(state, req, Some(answer.as_ref().unwrap_or(&Value::Null))).await;
        }
        let Some(answer) = answer else {
            ended = "a step of the look into Azure gave no answer";
            planned.gaps.push(String::from(ended));
            break;
        };
        let times: Vec<String> = answer["results"].as_array().into_iter().flatten().map(|r| format!("{} {} ms", text(r, "kind"), r["ms"])).collect();
        eprintln!("chat evidence: step {step} of a look into Azure at {} s: {}", started.elapsed().as_secs(), times.join(", "));
        for (read, found) in reads.iter().zip(answer["results"].as_array().into_iter().flatten()) {
            let found = &without_false_zero(read, found);
            let waits = is_offer(read) && found["denied"].as_array().is_some_and(|denied| !denied.is_empty());
            results.push(if waits { inside_machines::offer_text(step, read) } else { result_text(step, read, found) });
            cut |= is_cut(found);
            planned.access.as_person += usize::from(found["as_person"] == true);
            planned.access.person_lacks |= found["person_lacks"] == true;
            for right in found["denied"].as_array().into_iter().flatten() {
                if !refused_rights.iter().any(|known| (&known["role"], &known["scope"]) == (&right["role"], &right["scope"])) {
                    refused_rights.push(right.clone());
                }
            }
            let plain = without_title(read);
            failed.retain(|(before, _)| *before != plain);
            if found["ok"] == true && is_code_read(read) {
                code_read = true;
                planned.results.push(LookupResult { source: String::from(code_of_repositories::SOURCE), ..record_of(found, &now_utc_iso()) });
            } else if waits {
                // Nothing was tried and nothing failed.
            } else if found["ok"] == true {
                read_at = text(&answer, "read_at").to_string();
                let mut record = record_of(found, &read_at);
                if text(read, "kind") == "query" && !text(read, "query").is_empty() {
                    record.log_query = json!({"name": text(found, "title"), "target": read["target"], "query": redact_sensitive_text(text(read, "query")), "hours": read["hours"]});
                }
                planned.results.push(record);
            } else {
                let why = text(found, "error");
                log_failed_read(text(read, "kind"), why);
                if why.contains("in time") && !again.contains(&plain) {
                    // A busy service often answers the second time. A third try would only cost the time of the answer.
                    asked.retain(|before| *before != plain);
                    again.push(plain.clone());
                }
                failed.push((plain, format!("{}: {why}", text(found, "title"))));
            }
        }
        if let Some(tx) = progress {
            planned.read_ms = u64::try_from(started.elapsed().as_millis()).unwrap_or(0);
            let mut so_far = records_step(planned, english);
            so_far["status"] = json!("running");
            let _ = tx.send(make_sse_event("trajectory", &so_far)).await;
        }
        if only_offers && !read_at.is_empty() {
            // Azure has shown what it can. Only the person can open the rest, so another step would bring nothing.
            ended = "";
            break;
        }
    }
    if never_corrected {
        planned.gaps.push(String::from("a part of the look into Azure could not be asked in a valid way, so that part was not checked"));
    }
    let open = unfinished(ended, &missing, &failed, refused_rights.iter().filter(|right| !right["detail"].is_object()).count(), &planned.gaps[gaps_before..], cut);
    // A fact that a whole look shows directly needs no judge. Everything else is weighed once before the answer is written.
    planned.verdict_known = fact && open.is_empty();
    if (code_read || !read_at.is_empty()) && !planned.verdict_known && (results.len() > 1 || planned.points.len() != 1 || !open.is_empty()) {
        if let Some(tx) = progress {
            let label = if english { "Weighing what was found" } else { "찾은 내용을 종합해 판단하는 중" };
            let _ = tx.send(make_sse_event("status", &json!({ "label": label }))).await;
        }
        let ask = json!({
            "question": steering::question_with(&req.raw_prompt, &planned.added), "history": history, "records": records, "results": within_limit(&results), "scope": scope,
            "now": now_utc_iso(), "judge": true, "why": why, "unfinished": open,
        });
        weigh(state, auth, req, planned, &ask, progress).await;
    }
    if !refused_rights.is_empty() {
        let needs = crate::domains::settings::access_needs_for_chat(state, refused_rights);
        let missing = tokio::time::timeout(RIGHTS_DEADLINE, needs).await.unwrap_or_default();
        planned.gaps.extend(missing.iter().map(|need| {
            if need["inside"].is_object() {
                return String::from("what the system inside the machine knows was not read. A card under the answer shows the exact commands, and the person runs them once with their own right. Say in one line what they would settle");
            }
            format!("the role {} is missing for a part of {}. A card under the answer lets the person read it once with their own rights or give the role, so say in one line what was not read and do not explain how to give a role", text(need, "role"), text(&need["place"], if english { "en" } else { "ko" }))
        }));
        planned.access.missing.extend(missing);
    }
    planned.failed_reads.extend(failed.into_iter().map(|(_, why)| why));
    if !read_at.is_empty() {
        planned.results.push(places_of(&scope, &read_at, english));
    }
    fact
}

/// Has the results weighed once as a whole. Without an answer the verdict stays to be found while the answer is written.
async fn weigh(state: &AppState, auth: &SafeAuthHeaders, req: &ParsedStreamRequest, planned: &mut PlannedEvidence, ask: &Value, progress: Option<&tokio::sync::mpsc::Sender<Event>>) {
    if let Some(last) = post_to_operator(&state.upstream, auth, "/chat/next-reads", ask, JUDGE_DEADLINE).await {
        add_usage(&mut planned.usage, &last["usage"]);
        let points = points_of(&last, planned);
        planned.verdict_known = !points.is_empty();
        if planned.verdict_known {
            // The answer takes most of a minute to write. The verdict and its first reasons are known now.
            planned.sound_points = sound_words(req, planned, &points);
            if let Some(tx) = progress {
                show_words(&planned.sound_points[..planned.sound_points.len().min(POINTS_SHOWN)], true, tx).await;
            }
            planned.points = points;
            planned.causes = sound_causes(req, planned, &last["causes"]);
            planned.lesson = sound_lesson(req, planned, &last["lesson"]);
        }
    }
}

/// Only a part of what a read found is shown.
fn is_cut(found: &Value) -> bool {
    let shown = found["lines"].as_array().map_or(0, Vec::len);
    found["ok"] == true && (!text(found, "note").is_empty() || found["total"].as_u64().is_some_and(|total| total > shown as u64))
}

/// What keeps a look from being whole, for the one who weighs its results. Empty when nothing does, and only then
/// may the word of the model that the results show the answer directly stand alone.
fn unfinished(ended: &str, missing: &str, failed: &[(Value, String)], refused_rights: usize, gaps: &[String], cut: bool) -> String {
    let mut open: Vec<String> = Vec::new();
    if !ended.is_empty() {
        open.push(format!("{ended}."));
        if !missing.is_empty() {
            open.push(format!("Still wanted before the last reads: {missing}."));
        }
    }
    open.extend(gaps.iter().filter(|gap| gap.as_str() != ended).map(|gap| format!("Not known: {gap}.")));
    open.extend(failed.iter().take(6).map(|(_, why)| format!("Not read: {}.", why.chars().take(200).collect::<String>())));
    if refused_rights > 0 {
        open.push(String::from("FDAI lacks the right to read a part, so nothing is known about that part."));
    }
    if cut {
        open.push(String::from("At least one result shows only a part of its rows."));
    }
    open.join(" ")
}

/// Lines of the model over what Azure has shown so far, as a person may read them. Only those that pass
/// the check of an answer are left.
fn sound_words(req: &ParsedStreamRequest, planned: &PlannedEvidence, lines: &[String]) -> Vec<String> {
    let seen = seen_text(planned);
    let hidden = if asked_in_english(req) { "(a person, name hidden)" } else { "(이름을 숨긴 사람)" };
    let lines: Vec<String> = lines.iter().map(|line| clean_line(&korean_times_of_model(line, &seen)).replace("[REDACTED:EMAIL]", hidden)).filter(|line| !line.is_empty()).collect();
    if lines.is_empty() {
        return lines;
    }
    let facts = planned_payload(req, planned, &PriorTurns { identifiers: &[], history: &[] }, "").2;
    sound_lines(&facts, &lines)
}

/// The weighed causes as a person may read them. One with a name or a value that no result holds is left out.
fn sound_causes(req: &ParsedStreamRequest, planned: &PlannedEvidence, causes: &Value) -> Vec<Value> {
    causes.as_array().into_iter().flatten().filter_map(|one| {
        let words = [text(one, "cause"), text(one, "because")].map(|line| sound_words(req, planned, &[line.to_string()]).concat());
        words.iter().all(|line| !line.is_empty()).then(|| json!({"cause": words[0], "verdict": one["verdict"], "because": words[1]}))
    }).collect()
}

/// What the look taught about the environment, as a note to offer. One with a name or value that no result
/// holds is left out.
fn sound_lesson(req: &ParsedStreamRequest, planned: &PlannedEvidence, lesson: &Value) -> Value {
    let words = sound_words(req, planned, &[text(lesson, "text").to_string()]).concat();
    if words.is_empty() { Value::Null } else { json!({"text": words, "target": lesson["target"]}) }
}

fn points_of(next: &Value, planned: &PlannedEvidence) -> Vec<String> {
    let seen = seen_text(planned);
    next["points"].as_array().into_iter().flatten().filter_map(Value::as_str).map(|point| korean_times_of_model(point, &seen)).collect()
}

fn without_title(read: &Value) -> Value {
    let mut plain = read.clone();
    plain.as_object_mut().map(|fields| fields.remove("title"));
    plain
}

/// The subscriptions that were read. An answer that names one of them, in a command or a table, names something real.
fn places_of(scope: &Value, read_at: &str, english: bool) -> LookupResult {
    let places = scope.as_array().map(Vec::as_slice).unwrap_or_default();
    LookupResult {
        source: String::from(SOURCE),
        what: String::from(if english { "observed subscriptions" } else { "관찰하는 구독" }),
        total: i64::try_from(places.len()).ok(),
        listed: places.len(),
        lines: places.iter().map(|place| format!("subscription {} | id {}", text(place, "name"), text(place, "subscription"))).collect(),
        observed_at: read_at.to_string(),
        ..LookupResult::default()
    }
}

/// Looks into Azure, and leaves out what it replaced.
pub(super) async fn look(
    state: &AppState,
    auth: &SafeAuthHeaders,
    req: &ParsedStreamRequest,
    history: &str,
    planned: &mut PlannedEvidence,
    progress: Option<&tokio::sync::mpsc::Sender<Event>>,
) {
    let fact = investigate(state, auth, req, history, planned, progress).await;
    drop_unread(&mut planned.results);
    if fact && !planned.has_azure() {
        // The stored records hold it, so this is a short answer like any other one from them.
        planned.plan.live = false;
        planned.points.clear();
    }
}

/// What was not read, for the prompt of the answer.
pub(super) fn gaps_text(planned: &PlannedEvidence) -> String {
    let mut out = String::new();
    if !planned.points.is_empty() {
        out.push_str(&format!(
            "[POINTS THAT THE ANSWER HAS TO MAKE]\nWorked out from the results when the look ended. Compare each with the records: the records are right when they differ. Make every one of them, in this order, and add the details, tables and complete commands that belong to it.\n- {}\n",
            planned.points.join("\n- ")
        ));
    }
    if !planned.causes.is_empty() {
        out.push_str("[BELOW THE ANSWER] The person sees a table of the causes that were weighed, each with its verdict and reason. Name the most likely one and what follows from it. Do not repeat the table or list again what is ruled out.\n");
    }
    if !planned.lesson.is_null() {
        out.push_str("[BELOW THE ANSWER] FDAI offers there to keep what this look taught as a note. Do not offer to remember anything.\n");
    }
    if !planned.gaps.is_empty() {
        out.push_str(&format!("[NOT CHECKED OR ONLY IN PART]\n- {}\n", planned.gaps.join("\n- ")));
    }
    if !planned.failed_reads.is_empty() {
        out.push_str(&format!(
            "[READS THAT FAILED] Say nothing about one that another record answers. Otherwise tell what is missing and why.\n- {}\n",
            planned.failed_reads.join("\n- ")
        ));
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_time_of_azure_becomes_korean_time() {
        assert_eq!(korean_times("Total at 2026-12-28T16:02:03.1234567Z, then T and 2026-12-28T01:00Z."),
            "Total at 2026-12-29 01:02:03 KST, then T and 2026-12-28 10:00:00 KST.");
        assert_eq!(korean_times("한글T 2026-12-28Tx"), "한글T 2026-12-28Tx");
    }

    #[test]
    fn a_korean_time_that_the_model_calls_utc_is_not_moved_again() {
        let seen = "stopped | observed 2026-12-30 04:37:27 KST; failed 2026-12-30 01:05:40 KST";
        assert_eq!(korean_times_of_model("꺼짐 2026-12-30T04:37:27Z, 실패 2026-12-29T16:05:40Z", seen), "꺼짐 2026-12-30 04:37:27 KST, 실패 2026-12-30 01:05:40 KST");
        assert_eq!(korean_times_of_model("ZooKeeper Z", seen), "ZooKeeper Z");
    }

    #[test]
    fn a_read_tells_what_it_leaves_out_and_an_empty_one_is_measured() {
        let record = record_of(&json!({"title": "VM", "ok": true, "total": 9, "lines": ["name: a"], "note": "only 1 of 9 rows are shown"}), "2026-12-28T01:00:00Z");
        assert_eq!((record.total, record.listed, record.lines.len()), (Some(9), 1, 2));
        let none = record_of(&json!({"title": "VM", "ok": true, "total": 0, "lines": []}), "");
        assert!(none.lines[0].contains("measured"));
        let failed = result_text(2, &json!({"title": "x", "query": "resources"}), &json!({"title": "x", "ok": false, "error": "HTTP 400"}));
        assert!(failed.contains("FAILED: HTTP 400") && failed.contains("resources"));
    }

    #[test]
    fn only_a_record_that_answers_nothing_leaves_a_lookup_open() {
        let lookup = |source: &str, name: &str| EvidenceLookup {
            source: source.into(), names: if name.is_empty() { Vec::new() } else { vec![name.into()] }, ..EvidenceLookup::default()
        };
        let seen = |source: &str, total: Option<i64>, at: &str| LookupResult { source: source.into(), total, observed_at: at.into(), ..LookupResult::default() };
        // An old record still answers. So does a measured zero.
        assert!(!leaves_open(&lookup("resource", "vm-a"), &seen("resource", Some(1), "2026-12-01T00:00:00Z")));
        assert!(!leaves_open(&lookup("resource", ""), &seen("resource", Some(0), "2026-12-01T00:00:00Z")));
        assert!(leaves_open(&lookup("resource", ""), &LookupResult { settings_unheld: true, ..seen("resource", Some(3), "") }));
        assert!(!leaves_open(&lookup("audit", ""), &seen("audit", None, "")));
        // A forecast rests on values too, and Azure may hold the ones that FDAI does not collect.
        assert!(leaves_open(&lookup("forecast", "psql-a"), &seen("forecast", Some(0), "")));
        assert!(leaves_open(&EvidenceLookup { unmatched: vec!["storage".into()], ..lookup("forecast", "psql-a") }, &seen("forecast", Some(4), "2026-12-01T00:00:00Z")));
        // No stored day of costs is no cost of zero.
        assert!(leaves_open(&lookup("cost", ""), &seen("cost", Some(0), "")) && !leaves_open(&lookup("cost", ""), &seen("cost", Some(4), "")));
        // Nothing was collected, or the read failed.
        assert!(leaves_open(&lookup("resource", "vm-a"), &seen("resource", Some(0), "")));
        assert!(leaves_open(&lookup("metric", "vm-a"), &seen("metric", Some(0), "")) && leaves_open(&lookup("log", ""), &seen("log", None, "")));
        assert!(!leaves_open(&lookup("log", ""), &LookupResult { before_records: true, ..seen("log", None, "") }));
    }

    #[test]
    fn a_live_read_replaces_only_what_could_not_be_read() {
        let old = LookupResult { source: "resource".into(), total: Some(1), observed_at: "2026-12-01T00:00:00Z".into(), ..LookupResult::default() };
        let unread = LookupResult { source: "log".into(), ..LookupResult::default() };
        let mut stored = vec![old.clone(), unread.clone()];
        drop_unread(&mut stored);
        assert_eq!(stored.len(), 2);
        stored.push(LookupResult { source: SOURCE.into(), ..LookupResult::default() });
        drop_unread(&mut stored);
        assert_eq!(stored.iter().map(|r| r.source.as_str()).collect::<Vec<_>>(), ["resource", SOURCE]);
    }

    #[test]
    fn the_places_that_were_read_are_named() {
        let places = places_of(&json!([{"name": "prod", "subscription": "0000-1"}]), "2026-12-28T17:00:00Z", false);
        assert_eq!((places.total, places.lines), (Some(1), vec![String::from("subscription prod | id 0000-1")]));
    }

    #[test]
    fn a_look_cut_by_time_says_what_was_still_wanted() {
        let limit = "the look into Azure ended because of its time limit";
        let open = unfinished(limit, "the error lines of shop", &[], 0, &[String::from(limit)], false);
        assert!(open.contains("time limit") && open.contains("the error lines of shop"));
        assert_eq!(open.matches("time limit").count(), 1);
        assert!(unfinished("a step of the look into Azure gave no answer", "", &[], 0, &[], false).contains("no answer"));
    }

    #[tokio::test]
    async fn only_a_weighing_that_answered_gives_a_known_verdict() {
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.expect("bind");
        let operator = format!("http://{}", listener.local_addr().expect("address"));
        let reply = |axum::Json(ask): axum::Json<Value>| async move {
            let points = if ask["question"] == "answers" { json!(["서버가 꺼져 있습니다."]) } else { json!([]) };
            axum::Json(json!({"available": ask["question"] == "answers", "points": points}))
        };
        let server = tokio::spawn(async move { axum::serve(listener, axum::Router::new().route("/chat/next-reads", axum::routing::post(reply))).await });
        let root = std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("..");
        let state = AppState::from_repo_root(root, operator);
        let req = parse_stream_request(&json!({"message": "왜 느려?", "request_id": "req-1", "session_id": "conv-1"}));
        for (question, known) in [("fails", false), ("answers", true)] {
            let mut planned = PlannedEvidence { points: vec![String::from("from the last step")], ..PlannedEvidence::unread() };
            weigh(&state, &SafeAuthHeaders::default(), &req, &mut planned, &json!({"question": question, "judge": true}), None).await;
            assert_eq!(planned.verdict_known, known, "{question}");
            assert_eq!(planned.points.len(), 1);
        }
        server.abort();
    }

    #[test]
    fn a_yes_or_no_over_a_part_that_was_refused_or_cut_is_weighed() {
        assert_eq!(unfinished("", "", &[], 0, &[], false), "");
        assert!(unfinished("", "", &[(json!({}), String::from("stores: HTTP 403"))], 0, &[], false).contains("HTTP 403"));
        assert!(unfinished("", "", &[], 1, &[], false).contains("lacks the right"));
        assert!(!unfinished("", "", &[], 0, &[String::from("one subscription did not answer")], false).is_empty());
        assert!(!unfinished("", "", &[], 0, &[], true).is_empty());
        let found = |total: u64, note: &str| json!({"ok": true, "lines": ["a"], "total": total, "note": note});
        assert!(is_cut(&found(4, "")) && is_cut(&found(1, "only a part")) && !is_cut(&found(1, "")));
    }

    #[test]
    fn a_part_that_resource_graph_lacks_is_unknown_and_not_zero() {
        let of = |query: &str, lines: Value| without_false_zero(&json!({"kind": "graph", "query": query}), &json!({"ok": true, "total": 0, "title": "x", "lines": lines}));
        let policy = of("resources | where type =~ 'microsoft.storage/storageAccounts/managementPolicies'", json!([]));
        assert!(policy["ok"] == false && result_text(1, &json!({}), &policy).contains("is unknown"));
        assert_eq!(of("resources | where type =~ 'microsoft.storage/storageaccounts'", json!([]))["ok"], true);
        assert_eq!(of("resources | where type =~ 'microsoft.sql/servers/databases'", json!(["name: a"]))["ok"], true);
        assert_eq!(of("dnsresources | where type =~ 'microsoft.network/privatednszones/a'", json!([]))["ok"], true);
    }

    #[test]
    fn an_empty_search_for_a_resource_tells_the_model_not_to_repeat_it() {
        let found = json!({"ok": true, "lines": [], "total": 0, "title": "settings"});
        let said = |kind: &str| result_text(2, &json!({"kind": kind, "title": "settings"}), &found).contains("was deleted since");
        assert!(said("graph") && said("group"));
        assert!(!said("query") && !said("activity"));
    }

    #[test]
    fn the_newest_results_stay_whole() {
        let all: Vec<String> = ["old", "mid", "new"].iter().map(|name| format!("{name}{}", "x".repeat(13_000))).collect();
        let text = within_limit(&all);
        assert!(text.contains(&all[2]) && text.contains(&all[1]) && !text.contains(&all[0]) && text.starts_with("old"));
        assert!(text.contains("shortened here"));
    }

    #[test]
    fn the_tokens_of_all_steps_are_added() {
        let mut sum = Some(json!({"input_tokens": 5}));
        add_usage(&mut sum, &json!({"input_tokens": 7, "output_tokens": 2}));
        assert_eq!(sum, Some(json!({"input_tokens": 12, "output_tokens": 2})));
    }
}
