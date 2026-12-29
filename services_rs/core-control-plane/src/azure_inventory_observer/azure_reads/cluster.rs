//! The inside of one AKS cluster, read at this moment with the reader identity of Core.
//!
//! Only clusters with Entra sign-in are read. Their access file holds an address and a certificate, but no
//! password. The certificate or token that other clusters put into it would open the cluster as an
//! administrator, so that file is never asked for.

use super::*;
use crate::aks_observer_snapshot::ClusterApi;
use crate::azure_log_observer::AzureLogObserverState;
use fdai_domain_core::conversation_grounding::cluster_read::OBJECTS;
use fdai_domain_core::telemetry_governance::redact_untrusted_log_payload;
use fdai_http_runtime::base64::{engine::general_purpose::STANDARD, Engine as _};
use std::sync::OnceLock;

/// The application of AKS in Entra. It is the same in every tenant.
const AUDIENCE: &str = "6dae42f8-4368-4678-94ff-3960e28e3630";
const ANSWER_TIME: Duration = Duration::from_secs(9);
const PAGE: usize = 500;
const MAX_PAGES: usize = 6;
/// Lines of each part of the overview.
const SHOWN: usize = 40;
/// Bytes of a log that are read when the lines with one text are looked for.
const LOG_BYTES: usize = 4_000_000;
const JSON: &str = "application/json";

/// The objects of one kind, or why they are not known.
struct Listed {
    items: Vec<Value>,
    cut: bool,
}

fn words_of<'a>(value: &'a Value, path: &str) -> &'a str {
    value.pointer(path).and_then(Value::as_str).unwrap_or("")
}

fn number(value: &Value, path: &str) -> i64 {
    value.pointer(path).and_then(Value::as_i64).unwrap_or(0)
}

fn each<'a>(value: &'a Value, path: &str) -> impl Iterator<Item = &'a Value> {
    value.pointer(path).and_then(Value::as_array).into_iter().flatten()
}

fn full_name(item: &Value) -> String {
    let (space, name) = (words_of(item, "/metadata/namespace"), words_of(item, "/metadata/name"));
    if space.is_empty() { name.to_string() } else { format!("{space}/{name}") }
}

/// `2026-12-29T01:00:00Z` as `12-29 10:00` in Korean time.
fn time(at: &str) -> String {
    in_korea(at.get(..16).unwrap_or(at))
}

/// Address and certificate of the access file. Nothing else of it is looked at.
fn address_and_certificate(file: &str) -> Option<(String, Vec<u8>)> {
    let field = |key: &str| file.lines().find_map(|line| line.trim().trim_start_matches("- ").strip_prefix(key)).map(|v| v.trim().trim_matches('"').to_string());
    let server = field("server:")?;
    let rest = server.strip_prefix("https://")?;
    let (host, port) = rest.trim_end_matches('/').split_once(':').unwrap_or((rest.trim_end_matches('/'), "443"));
    // The token goes only to a cluster of Azure.
    let of_azure = [".azmk8s.io", ".azmk8s.us", ".azmk8s.cn"].iter().any(|end| host.ends_with(end));
    if !of_azure || !host.chars().all(|c| c.is_ascii_alphanumeric() || "-.".contains(c)) || port != "443" {
        return None;
    }
    Some((format!("https://{host}:443"), STANDARD.decode(field("certificate-authority-data:")?).ok()?))
}

/// The answer of a cluster that is no list, in words that help with the next step.
fn refusal(status: StatusCode, body: &[u8], about: &str) -> String {
    let said = serde_json::from_slice::<Value>(body).ok().map(|v| words_of(&v, "/message").chars().take(200).collect::<String>()).unwrap_or_default();
    match status {
        // The built-in reader role of AKS has no right for the kinds outside of a namespace, except namespaces.
        StatusCode::FORBIDDEN if ["nodes", "persistentvolumes"].contains(&about) => format!("the reader role of AKS does not include {about}, so FDAI may not read them in this cluster"),
        StatusCode::FORBIDDEN => format!("the reader identity of FDAI may not read {about} in this cluster. It needs the role Azure Kubernetes Service RBAC Reader there"),
        StatusCode::UNAUTHORIZED => String::from("the cluster did not accept the sign-in of the reader identity of FDAI"),
        StatusCode::NOT_FOUND => format!("the cluster has no {about}"),
        other => format!("the cluster answered {other} for {about}. {said}"),
    }
}

fn path_of(object: &str, namespace: &str, name: &str, query: &str) -> String {
    let (_, root, _) = OBJECTS.into_iter().find(|(known, _, _)| *known == object).unwrap_or(OBJECTS[0]);
    let kind = match object {
        "podusage" => "pods",
        "nodeusage" => "nodes",
        other => other,
    };
    let space = if namespace.is_empty() { String::new() } else { format!("/namespaces/{namespace}") };
    let one = if name.is_empty() { String::new() } else { format!("/{name}") };
    format!("{root}{space}/{kind}{one}{query}")
}

async fn list(api: &ClusterApi, object: &str, namespace: &str, filter: &str) -> Result<Listed, String> {
    let (mut items, mut next) = (Vec::new(), String::new());
    for _ in 0..MAX_PAGES {
        let query = format!("?limit={PAGE}{filter}{}", if next.is_empty() { String::new() } else { format!("&continue={}", in_url(&next)) });
        let (status, body) = api.get(&path_of(object, namespace, "", &query), JSON, ANSWER_TIME).await?;
        if status != StatusCode::OK {
            return Err(refusal(status, &body, object));
        }
        let mut page: Value = serde_json::from_slice(&body).map_err(|_| format!("the list of {object} is not readable"))?;
        if let Value::Array(more) = page["items"].take() {
            items.extend(more);
        }
        next = words_of(&page, "/metadata/continue").to_string();
        if next.is_empty() {
            return Ok(Listed { items, cut: false });
        }
    }
    Ok(Listed { items, cut: true })
}

/// Why a container waits or how it ended.
fn state_of(state: &Value) -> String {
    let (waits, ended) = (&state["waiting"], &state["terminated"]);
    if waits.is_object() {
        let message: String = words_of(waits, "/message").split_whitespace().collect::<Vec<_>>().join(" ").chars().take(220).collect();
        return format!("waits: {}{}", words_of(waits, "/reason"), if message.is_empty() { message } else { format!(" ({message})") });
    }
    if ended.is_object() {
        return format!("ended: {} with exit code {} at {}", words_of(ended, "/reason"), number(ended, "/exitCode"), time(words_of(ended, "/finishedAt")));
    }
    String::new()
}

/// One pod in one line, and whether something is wrong with it.
fn pod_line(pod: &Value) -> (bool, String) {
    let phase = words_of(pod, "/status/phase");
    let statuses: Vec<&Value> = each(pod, "/status/initContainerStatuses").chain(each(pod, "/status/containerStatuses")).collect();
    let of_app: Vec<&Value> = each(pod, "/status/containerStatuses").collect();
    let ready = of_app.iter().filter(|s| s["ready"] == true).count();
    let wanted = each(pod, "/spec/containers").count();
    let restarts: i64 = statuses.iter().map(|s| number(s, "/restartCount")).sum();
    let mut said = Vec::new();
    for status in &statuses {
        let name = words_of(status, "/name");
        let (now, before) = (state_of(&status["state"]), state_of(&status["lastState"]));
        let is_done = number(status, "/state/terminated/exitCode") == 0 && status["state"]["terminated"].is_object();
        if !now.is_empty() && !is_done {
            said.push(format!("{name} {now}"));
        }
        if !before.is_empty() {
            said.push(format!("{name} before that {before}"));
        }
    }
    // A pod that found no node, or that lost it, says so in its conditions.
    for condition in each(pod, "/status/conditions").filter(|c| c["status"] == "False" && words_of(c, "/type") == "PodScheduled") {
        said.push(format!("not scheduled: {}", words_of(condition, "/message").chars().take(260).collect::<String>()));
    }
    let reason = words_of(pod, "/status/reason");
    if !reason.is_empty() {
        said.push(format!("{reason} {}", words_of(pod, "/status/message").chars().take(200).collect::<String>()));
    }
    let leaving = words_of(pod, "/metadata/deletionTimestamp");
    if !leaving.is_empty() {
        said.push(format!("is being removed since {}", time(leaving)));
    }
    let wrong = phase != "Succeeded" && (phase != "Running" || ready < wanted || !leaving.is_empty() || statuses.iter().any(|s| s["state"]["waiting"].is_object()));
    let owner = each(pod, "/metadata/ownerReferences").next().map(|o| format!(" | of {} {}", words_of(o, "/kind"), words_of(o, "/name"))).unwrap_or_default();
    let line = format!(
        "{} | {phase} | ready {ready} of {wanted} | restarts {restarts} | node {} | since {}{owner}{}",
        full_name(pod), words_of(pod, "/spec/nodeName"), time(words_of(pod, "/metadata/creationTimestamp")),
        if said.is_empty() { String::new() } else { format!(" | {}", said.join("; ")) },
    );
    (wrong, line)
}

/// The replicas that a workload wants and has. A `DaemonSet` counts in other fields.
fn replicas(kind: &str, item: &Value) -> (i64, i64) {
    if kind == "daemonsets" {
        return (number(item, "/status/desiredNumberScheduled"), number(item, "/status/numberReady"));
    }
    (item.pointer("/spec/replicas").and_then(Value::as_i64).unwrap_or(1), number(item, "/status/readyReplicas"))
}

fn node_line(node: &Value, usage: &[Value]) -> (bool, String) {
    let bad: Vec<String> = each(node, "/status/conditions")
        .filter(|c| (words_of(c, "/type") == "Ready") != (words_of(c, "/status") == "True"))
        .map(|c| format!("{}={} since {} ({})", words_of(c, "/type"), words_of(c, "/status"), time(words_of(c, "/lastTransitionTime")), words_of(c, "/message").chars().take(160).collect::<String>()))
        .collect();
    let name = words_of(node, "/metadata/name");
    let used = usage.iter().find(|u| words_of(u, "/metadata/name") == name).map(|u| format!(" | uses cpu {} memory {}", words_of(u, "/usage/cpu"), words_of(u, "/usage/memory"))).unwrap_or_default();
    let closed = if node["spec"]["unschedulable"] == true { " | takes no new pods (cordoned)" } else { "" };
    let taints: Vec<String> = each(node, "/spec/taints").map(|t| format!("{}:{}", words_of(t, "/key"), words_of(t, "/effect"))).collect();
    let line = format!(
        "{name} | {} | {} | allocatable cpu {} memory {} pods {}{used}{closed}{}{}",
        if bad.iter().any(|b| b.starts_with("Ready")) { "NOT READY" } else { "ready" }, words_of(node, "/status/nodeInfo/kubeletVersion"),
        words_of(node, "/status/allocatable/cpu"), words_of(node, "/status/allocatable/memory"), words_of(node, "/status/allocatable/pods"),
        if taints.is_empty() { String::new() } else { format!(" | taints {}", taints.join(", ")) },
        if bad.is_empty() { String::new() } else { format!(" | {}", bad.join("; ")) },
    );
    (!bad.is_empty(), line)
}

fn event_time(event: &Value) -> &str {
    ["/lastTimestamp", "/series/lastObservedTime", "/eventTime", "/metadata/creationTimestamp"].iter().map(|at| words_of(event, at)).find(|t| !t.is_empty()).unwrap_or("")
}

fn event_line(event: &Value) -> String {
    let count = number(event, "/count").max(number(event, "/series/count")).max(1);
    let message = redact_untrusted_log_payload(&words_of(event, "/message").split_whitespace().collect::<Vec<_>>().join(" ")).sanitized;
    format!(
        "{} | {} | {} {}/{} | {count} times | {}", time(event_time(event)), words_of(event, "/reason"), words_of(event, "/involvedObject/kind"),
        words_of(event, "/involvedObject/namespace"), words_of(event, "/involvedObject/name"), message.chars().take(320).collect::<String>(),
    )
}

/// The newest first.
fn event_lines(mut events: Vec<Value>) -> Vec<String> {
    events.sort_by(|a, b| event_time(b).cmp(event_time(a)));
    events.iter().map(event_line).collect()
}

/// A part of the overview: its headline with the true count, and the first lines.
fn part(lines: &mut Vec<String>, headline: String, rows: Vec<String>) {
    let more = rows.len().saturating_sub(SHOWN);
    lines.push(headline);
    lines.extend(rows.into_iter().take(SHOWN).map(|row| format!("- {row}")));
    if more > 0 {
        lines.push(format!("- and {more} more that are not listed"));
    }
}

/// One object as a row, without what only Kubernetes itself needs.
fn whole(mut item: Value) -> Value {
    if let Some(meta) = item["metadata"].as_object_mut() {
        for key in ["managedFields", "uid", "resourceVersion", "generation"] {
            meta.remove(key);
        }
        if let Some(notes) = meta.get_mut("annotations").and_then(Value::as_object_mut) {
            // It repeats the object as text, with the values of its environment.
            notes.remove("kubectl.kubernetes.io/last-applied-configuration");
        }
    }
    item
}

fn list_line(object: &str, item: &Value) -> String {
    match object {
        "pods" => {
            let images: Vec<&str> = each(item, "/spec/containers").map(|c| words_of(c, "/image")).collect();
            format!("{} | images {}", pod_line(item).1, images.join(", "))
        }
        "events" => event_line(item),
        "nodes" => node_line(item, &[]).1,
        "deployments" | "statefulsets" | "daemonsets" | "replicasets" => {
            let (wants, has) = replicas(object, item);
            let images: Vec<&str> = each(item, "/spec/template/spec/containers").map(|c| words_of(c, "/image")).collect();
            format!("{} | ready {has} of {wants} | since {} | images {}", full_name(item), time(words_of(item, "/metadata/creationTimestamp")), images.join(", "))
        }
        "podusage" => {
            let of: Vec<String> = each(item, "/containers").map(|c| format!("{} cpu {} memory {}", words_of(c, "/name"), words_of(c, "/usage/cpu"), words_of(c, "/usage/memory"))).collect();
            format!("{} | {}", full_name(item), of.join("; "))
        }
        "nodeusage" => format!("{} | cpu {} memory {}", full_name(item), words_of(item, "/usage/cpu"), words_of(item, "/usage/memory")),
        _ => {
            let row = json!({"name": full_name(item), "spec": item["spec"], "status": item["status"], "ports": item["ports"], "subsets": item["subsets"]});
            row_lines(&[row], 900).0.concat()
        }
    }
}

/// So many lines as one result may hold.
fn bounded(rows: Vec<String>) -> Found {
    let (total, mut used, mut lines) = (rows.len(), 0, Vec::new());
    for row in rows {
        used += row.chars().count();
        if used > MAX_CHARS && !lines.is_empty() {
            break;
        }
        lines.push(row);
    }
    let notes = if lines.len() < total { vec![format!("only {} of {total} are shown, so give a namespace or a name", lines.len())] } else { Vec::new() };
    Found { lines, total, notes }
}

async fn state(api: &ClusterApi, namespace: &str) -> Result<Found, String> {
    let all = |object: &'static str| list(api, object, namespace, "");
    let (pods, deployments, stateful, daemons, volumes, nodes, usage, events) = tokio::join!(
        all("pods"), all("deployments"), all("statefulsets"), all("daemonsets"), all("persistentvolumeclaims"),
        list(api, "nodes", "", ""), list(api, "nodeusage", "", ""), list(api, "events", namespace, "&fieldSelector=type%21%3DNormal"),
    );
    let mut found = Found::default();
    // Without the pods nothing can be said about the state.
    let pods = pods?;
    let mut lines = Vec::new();
    let mut note = |what: &str, why: &str| found.notes.push(format!("{what} could not be read: {why}"));

    let seen: Vec<(bool, String)> = pods.items.iter().map(pod_line).collect();
    let done = pods.items.iter().filter(|p| words_of(p, "/status/phase") == "Succeeded").count();
    let wrong: Vec<String> = seen.iter().filter(|(wrong, _)| *wrong).map(|(_, line)| line.clone()).collect();
    part(&mut lines, format!("pods: {} in all{}, {} finished, {} not healthy", seen.len(), if pods.cut { " (more were not read)" } else { "" }, done, wrong.len()), wrong);
    let mut restarted: Vec<(i64, String)> = pods
        .items
        .iter()
        .zip(&seen)
        .filter(|(_, (wrong, _))| !wrong)
        .map(|(pod, (_, line))| (each(pod, "/status/containerStatuses").map(|s| number(s, "/restartCount")).sum(), line.clone()))
        .filter(|(count, _)| *count > 0)
        .collect();
    restarted.sort_by_key(|(count, _)| std::cmp::Reverse(*count));
    part(&mut lines, format!("healthy pods that restarted before: {}", restarted.len()), restarted.into_iter().map(|(_, line)| line).take(15).collect());

    let (mut workloads, mut short) = (0, Vec::new());
    for (kind, listed) in [("deployments", deployments), ("statefulsets", stateful), ("daemonsets", daemons)] {
        match listed {
            Ok(listed) => {
                workloads += listed.items.len();
                for item in &listed.items {
                    let (wants, has) = replicas(kind, item);
                    if has < wants {
                        let why: Vec<String> = each(item, "/status/conditions").filter(|c| c["status"] == "False" || words_of(c, "/type") == "ReplicaFailure").map(|c| words_of(c, "/message").chars().take(200).collect()).collect();
                        short.push(format!("{} {} | ready {has} of {wants} | {}", kind.trim_end_matches('s'), full_name(item), why.join("; ")));
                    }
                }
            }
            Err(why) => note(kind, &why),
        }
    }
    part(&mut lines, format!("workloads: {workloads} in all, {} with missing replicas", short.len()), short);

    match volumes {
        Ok(listed) => {
            let waiting: Vec<String> = listed.items.iter().filter(|v| words_of(v, "/status/phase") != "Bound").map(|v| format!("{} | {} | class {}", full_name(v), words_of(v, "/status/phase"), words_of(v, "/spec/storageClassName"))).collect();
            part(&mut lines, format!("volume claims: {} in all, {} not bound", listed.items.len(), waiting.len()), waiting);
        }
        Err(why) => note("volume claims", &why),
    }
    match nodes {
        Ok(listed) => {
            let usage = usage.map(|u| u.items).unwrap_or_default();
            let mut rows: Vec<(bool, String)> = listed.items.iter().map(|n| node_line(n, &usage)).collect();
            rows.sort_by_key(|(bad, _)| !bad);
            let bad = rows.iter().filter(|(bad, _)| *bad).count();
            part(&mut lines, format!("nodes: {} in all, {bad} with a problem", rows.len()), rows.into_iter().map(|(_, line)| line).collect());
        }
        Err(why) => {
            note("nodes", &format!("{why}. The state of the node pools is in Resource Graph and in metrics"));
            if let Ok(usage) = usage {
                part(&mut lines, format!("use of {} nodes", usage.items.len()), usage.items.iter().map(|u| list_line("nodeusage", u)).collect());
            }
        }
    }
    match events {
        Ok(listed) => {
            let rows = event_lines(listed.items);
            part(&mut lines, format!("warning events that the cluster still keeps, which is mostly the last hour: {}", rows.len()), rows);
        }
        Err(why) => note("events", &why),
    }
    lines.insert(0, String::from("times in Korean time (KST)"));
    found.total = lines.len();
    found.lines = lines;
    Ok(found)
}

/// The text of a log, or `None` when the node already removed it. The cluster then answers with one sentence.
async fn log_text(api: &ClusterApi, read: &Value, previous: bool, tail: usize) -> Result<Option<String>, String> {
    let of = |key: &str| read[key].as_str().unwrap_or("");
    let mut query = format!("/log?timestamps=true&limitBytes={LOG_BYTES}&tailLines={tail}");
    if !of("container").is_empty() {
        query.push_str(&format!("&container={}", of("container")));
    }
    if previous {
        query.push_str("&previous=true");
    }
    let (status, body) = api.get(&path_of("pods", of("namespace"), of("name"), &query), "*/*", ANSWER_TIME).await?;
    if status != StatusCode::OK {
        let said = serde_json::from_slice::<Value>(&body).ok().map(|v| words_of(&v, "/message").chars().take(300).collect::<String>()).unwrap_or_default();
        // It names the containers to choose from, or says that there was no earlier run.
        return Err(if status == StatusCode::BAD_REQUEST { said } else { refusal(status, &body, &format!("log of the pod {}. {said}", of("name"))) });
    }
    let text = String::from_utf8_lossy(&body).into_owned();
    Ok((!text.starts_with("unable to retrieve container logs")).then_some(text))
}

async fn logs(api: &ClusterApi, read: &Value) -> Result<Found, String> {
    let (contains, wanted) = (read["contains"].as_str().unwrap_or(""), usize::try_from(read["lines"].as_i64().unwrap_or(120)).unwrap_or(120));
    let tail = if contains.is_empty() { wanted } else { 20_000 };
    let previous = read["previous"] == true;
    let mut run = if previous { ", from the run before the last start" } else { "" };
    let mut text = log_text(api, read, previous, tail).await?;
    if previous && text.is_none() {
        // A container that waits for its next start has its last crash in the present log. The node keeps no older one.
        text = log_text(api, read, false, tail).await?;
        run = ", from the newest run, because the node no longer keeps the one before it";
    }
    let text = text.ok_or("the node no longer keeps this log. ContainerLogV2 may still have it")?;
    let low = contains.to_lowercase();
    let matching: Vec<&str> = text.lines().filter(|line| low.is_empty() || line.to_lowercase().contains(&low)).collect();
    // The newest lines count most, so they are kept when not all fit.
    let (mut lines, mut used) = (Vec::new(), 0);
    for line in matching.iter().rev().take(wanted) {
        let line: String = redact_untrusted_log_payload(line).sanitized.chars().take(700).collect();
        used += line.chars().count();
        if used > MAX_CHARS {
            break;
        }
        lines.push(line);
    }
    lines.reverse();
    let mut found = Found { total: matching.len(), notes: Vec::new(), lines };
    if found.lines.len() < matching.len() {
        found.notes.push(format!("the newest {} of {} lines are shown", found.lines.len(), matching.len()));
    }
    let about = if low.is_empty() { String::new() } else { format!(" with \"{contains}\" in the newest {} lines", text.lines().count()) };
    found.lines.insert(0, format!("{} lines{about}, times in UTC{run}", matching.len()));
    Ok(found)
}

async fn read_inside(api: &ClusterApi, read: &Value) -> Result<Found, String> {
    let of = |key: &str| read[key].as_str().unwrap_or("");
    let (object, namespace, name) = (of("object"), of("namespace"), of("name"));
    match of("what") {
        "logs" => logs(api, read).await,
        "list" if !name.is_empty() && object != "events" => {
            let (status, body) = api.get(&path_of(object, namespace, name, ""), JSON, ANSWER_TIME).await?;
            if status != StatusCode::OK {
                return Err(refusal(status, &body, &format!("{object} with the name {name}")));
            }
            let item: Value = serde_json::from_slice(&body).map_err(|_| String::from("the object is not readable"))?;
            Ok(Found::of_rows(&[whole(item)], 1))
        }
        "list" => {
            let filter = if name.is_empty() { String::new() } else { format!("&fieldSelector=involvedObject.name%3D{name}") };
            let listed = list(api, object, namespace, &filter).await?;
            let rows = if object == "events" { event_lines(listed.items) } else { listed.items.iter().map(|item| list_line(object, item)).collect() };
            let mut found = bounded(rows);
            found.lines.insert(0, format!("{} {object}{}", found.total, if listed.cut { ", and more that were not read" } else { "" }));
            Ok(found)
        }
        _ => state(api, namespace).await,
    }
}

impl Reader<'_> {
    pub(super) async fn cluster(&self, read: &Value) -> Result<Found, String> {
        let target = read["target"].as_str().unwrap_or("");
        let ids: Vec<String> = self.real_ids(&[target]).await.into_iter().filter(|id| id.to_ascii_lowercase().contains("/microsoft.containerservice/managedclusters/")).collect();
        let id = match ids.as_slice() {
            [id] => id.replace('\'', ""),
            [] => return Err(format!("no observed AKS cluster has the name {target}")),
            many => return Err(format!("several clusters have this name, so give the full id of one: {}", many.join(" and "))),
        };
        checked_read(&json!({"kind": "cluster", "target": id}), self.scope)?;
        let known = self
            .fixed(&format!(
                "resources | where id =~ '{id}' | project name, version = tostring(properties.currentKubernetesVersion), power = tostring(properties.powerState.code), \
                 provisioning = tostring(properties.provisioningState), entra = isnotnull(properties.aadProfile), private = tobool(properties.apiServerAccessProfile.enablePrivateCluster), \
                 pools = properties.agentPoolProfiles"
            ))
            .await?;
        let Some(cluster) = known.first() else { return Err(format!("no observed AKS cluster has the name {target}")) };
        let pools: Vec<String> = each(cluster, "/pools").map(|p| format!("{} {}x{} {} {}", words_of(p, "/name"), number(p, "/count"), words_of(p, "/vmSize"), words_of(p, "/powerState/code"), words_of(p, "/provisioningState"))).collect();
        let headline = row_lines(&[json!({"cluster": cluster["name"], "kubernetes": cluster["version"], "power": cluster["power"], "provisioning": cluster["provisioning"], "node pools": pools.join(", ")})], 1500).0.concat();
        if cluster["power"].as_str().is_some_and(|power| power.eq_ignore_ascii_case("stopped")) {
            return Ok(Found { lines: vec![headline, String::from("The cluster is stopped, so nothing runs in it and its inside can't be read.")], total: 1, notes: Vec::new() });
        }
        if cluster["entra"] != true && cluster["entra"] != 1 {
            return Err(format!("{headline}. This cluster has no Entra sign-in, so FDAI does not enter it: its access file would hold administrator rights. Use query with this cluster as target"));
        }
        let api = self.cluster_api(&id).await.map_err(|why| format!("{headline}. {why}"))?;
        let mut found = read_inside(&api, read).await.map_err(|why| {
            let way = if why.contains("not reachable") || why.contains("in time") {
                let closed = if cluster["private"] == true || cluster["private"] == 1 { "The cluster is private, so only its own network reaches it" } else { "Its interface may allow only some addresses" };
                format!(". {closed}. Use query with this cluster as target")
            } else {
                String::new()
            };
            format!("{headline}. {why}{way}")
        })?;
        found.lines.insert(0, headline);
        Ok(found)
    }

    async fn cluster_api(&self, id: &str) -> Result<ClusterApi, String> {
        static TOKEN: OnceLock<RwLock<Option<crate::azure_log_observer::CachedToken>>> = OnceLock::new();
        let url = format!("{}{id}/listClusterUserCredential?api-version=2024-05-01", self.base);
        let (file, token) = tokio::join!(
            // Azure refuses a POST without a length, and an empty body has none here.
            send_arm_json(Method::POST, &url, self.token, Some(json!({}))),
            AzureLogObserverState::acquire_cached_token(TOKEN.get_or_init(|| RwLock::new(None)), AUDIENCE, false),
        );
        let file = file.map_err(|why| {
            if why.contains("403") || why.contains("AuthorizationFailed") {
                String::from("the reader identity of FDAI may not ask for the address of the cluster. It needs the role Azure Kubernetes Service Cluster User Role there. Use query with this cluster as target")
            } else {
                plain_error(&why, "")
            }
        })?;
        let file = STANDARD.decode(words_of(&file, "/kubeconfigs/0/value")).ok().and_then(|raw| String::from_utf8(raw).ok()).unwrap_or_default();
        let (origin, certificate) = address_and_certificate(&file).ok_or("Azure gave no usable address of the cluster")?;
        ClusterApi::from_outside(origin, &certificate, token?)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_the_address_and_the_certificate_of_an_azure_cluster_are_taken() {
        let file = |server: &str| format!("clusters:\n- cluster:\n    certificate-authority-data: Y2E=\n    server: {server}\n  name: a\nusers:\n- user:\n    token: secret\n");
        assert_eq!(address_and_certificate(&file("https://a-1.hcp.westus3.azmk8s.io:443")), Some((String::from("https://a-1.hcp.westus3.azmk8s.io:443"), b"ca".to_vec())));
        for other in ["https://example.com:443", "http://a.azmk8s.io", "https://a.azmk8s.io.example.com", "https://a@b.azmk8s.io", "https://a.azmk8s.io:8443"] {
            assert_eq!(address_and_certificate(&file(other)), None, "{other}");
        }
    }

    #[test]
    fn a_pod_says_why_it_does_not_run() {
        let pod = |phase: &str, status: Value| json!({"metadata": {"name": "web-1", "namespace": "shop", "creationTimestamp": "2026-12-29T01:00:00Z"},
            "spec": {"containers": [{"name": "web"}]}, "status": {"phase": phase, "containerStatuses": [status]}});
        let (wrong, line) = pod_line(&pod("Running", json!({"name": "web", "ready": false, "restartCount": 7,
            "state": {"waiting": {"reason": "CrashLoopBackOff", "message": "back-off"}}, "lastState": {"terminated": {"reason": "OOMKilled", "exitCode": 137, "finishedAt": "2026-12-29T02:00:00Z"}}})));
        assert!(wrong && line.contains("restarts 7") && line.contains("web waits: CrashLoopBackOff (back-off)") && line.contains("before that ended: OOMKilled with exit code 137"), "{line}");
        assert!(!pod_line(&pod("Running", json!({"name": "web", "ready": true, "state": {"running": {}}}))).0);
        assert!(!pod_line(&pod("Succeeded", json!({"name": "web", "ready": false, "state": {"terminated": {"exitCode": 0, "reason": "Completed"}}}))).0);
        assert!(pod_line(&pod("Pending", json!({}))).0);
    }

    #[test]
    fn a_node_with_pressure_or_without_answer_has_a_problem() {
        let node = |ready: &str, memory: &str| json!({"metadata": {"name": "n1"}, "status": {"conditions": [{"type": "Ready", "status": ready}, {"type": "MemoryPressure", "status": memory}]}});
        assert!(!node_line(&node("True", "False"), &[]).0);
        assert!(node_line(&node("Unknown", "False"), &[]).1.contains("NOT READY"));
        assert!(node_line(&node("True", "True"), &[]).0);
    }

    #[test]
    fn an_object_loses_its_copy_and_its_secrets() {
        let item = json!({"metadata": {"name": "web", "managedFields": [{}], "annotations": {"kubectl.kubernetes.io/last-applied-configuration": "{\"x\":\"hunter2\"}"}},
            "spec": {"containers": [{"name": "web", "env": [{"name": "DB_PASSWORD", "value": "hunter2"}, {"name": "MODE", "value": "a"}]}]}});
        let line = Found::of_rows(&[whole(item)], 1).lines.concat();
        assert!(!line.contains("hunter2") && line.contains("{name=MODE, value=a}"), "{line}");
    }

    /// Against a real cluster: `FDAI_TEST_CLUSTER` is the folder with `origin`, `ca` and `token`.
    /// The database job of the CI runs every ignored test, so without that folder this one only says so.
    #[tokio::test]
    #[ignore = "needs a test cluster"]
    async fn a_real_cluster_is_read() -> Result<(), String> {
        let Ok(folder) = std::env::var("FDAI_TEST_CLUSTER") else {
            println!("not checked: FDAI_TEST_CLUSTER is not set");
            return Ok(());
        };
        let file = |name: &str| std::fs::read(format!("{folder}/{name}")).map_err(|e| e.to_string());
        let text = |name: &str| file(name).map(|raw| String::from_utf8_lossy(&raw).trim().to_string());
        let api = ClusterApi::from_outside(text("origin")?, &file("ca")?, text("token")?)?;
        for read in serde_json::from_str::<Vec<Value>>(&text("reads")?).map_err(|e| e.to_string())? {
            println!("== {read}");
            let checked = fdai_domain_core::conversation_grounding::cluster_read::checked_cluster_read(&read, "test");
            match checked {
                Ok(read) => match read_inside(&api, &read).await {
                    Ok(found) => println!("{}\nnotes: {:?}", found.lines.join("\n"), found.notes),
                    Err(why) => println!("ERROR {why}"),
                },
                Err(why) => println!("REFUSED {why}"),
            }
        }
        Ok(())
    }
}
