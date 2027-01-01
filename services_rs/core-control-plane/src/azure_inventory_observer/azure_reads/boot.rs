// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

//! What a virtual machine wrote to its console while it started, for a machine that does not come up.
//!
//! Azure gives the record only to a role that could also change the machine, so a person lends their own right.

use super::*;
use fdai_domain_core::telemetry_governance::redact_untrusted_log_payload;

const COMPUTE_API: &str = "2024-07-01";
const LAST_LINES: usize = 60;
const MAX_TROUBLE: usize = 25;
const MAX_LOG_BYTES: usize = 4_194_304;

/// Words of a start that went wrong, in Linux and in Windows.
/// Lines of every healthy start that hold such a word.
const HARMLESS: [&str; 6] = ["errors=remount-ro", "command line:", "correctable errors", "drm panic", "legacy timer interrupt", "failed boot detection"];
const TROUBLE: [&str; 24] = [
    "kernel panic", "emergency mode", "give root password", "failed", "error", "timed out", "unable to", "cannot", "not found", "no space left", "out of memory", "killed process",
    "call trace", "segfault", "corrupt", "read-only file system", "inconsistency", "superblock", "dependency failed", "grub rescue", "no bootable", "inaccessible", "bugcheck", "stop code",
];

/// A console writes colours, and a log blob is filled up with zeros.
fn plain(text: &str) -> Vec<String> {
    let mut lines: Vec<String> = Vec::new();
    for line in text.split(['\n', '\0']) {
        let (mut out, mut rest) = (String::new(), line);
        while let Some(at) = rest.find('\u{1b}') {
            out.push_str(&rest[..at]);
            let code = &rest[at + 1..];
            let end = code.strip_prefix('[').and_then(|code| code.find(|c: char| c.is_ascii_alphabetic()).map(|end| end + 2));
            rest = &code[end.unwrap_or(0)..];
        }
        out.push_str(rest);
        let line = out.split_whitespace().collect::<Vec<_>>().join(" ");
        if !line.is_empty() && lines.last() != Some(&line) {
            lines.push(line);
        }
    }
    lines
}

/// The lines of the last start that tell of trouble, and the last lines of all.
fn log_lines(text: &str) -> Vec<String> {
    let mut lines = plain(text);
    // One record holds several starts. A kernel begins with its version.
    if let Some(at) = lines.iter().rposition(|line| line.contains("Linux version ") || line.contains("Booting Linux")) {
        lines.drain(..at);
    }
    let shown = |line: &String| redact_untrusted_log_payload(line).sanitized.chars().take(300).collect::<String>();
    let is_trouble = |line: &&String| {
        let low = line.to_ascii_lowercase();
        // A unit that is being started or is fine only carries such a word in its name.
        let is_fine = ["ok ", "[ ok ]", "starting "].iter().any(|start| low.starts_with(start)) || HARMLESS.iter().any(|word| low.contains(word));
        !is_fine && TROUBLE.iter().any(|word| low.contains(word))
    };
    let trouble: Vec<&String> = lines.iter().filter(is_trouble).collect();
    let mut out = vec![format!("the record of the last start has {} lines, {} of them tell of trouble", lines.len(), trouble.len())];
    out.extend(trouble.iter().skip(trouble.len().saturating_sub(MAX_TROUBLE)).map(|line| format!("trouble: {}", shown(line))));
    out.extend(lines.iter().skip(lines.len().saturating_sub(LAST_LINES)).map(|line| format!("end: {}", shown(line))));
    if lines.last().is_some_and(|line| line.ends_with("login:")) || lines.iter().rev().take(8).any(|line| line.contains(" login:")) {
        out.insert(1, String::from("the start reached the sign-in prompt, so the system itself came up"));
    }
    out
}

/// Azure signs an address of its own storage. Nothing else is opened.
fn is_of_azure(url: &str) -> bool {
    let Some(host) = url.strip_prefix("https://").and_then(|rest| rest.split('/').next()) else { return false };
    let host = host.strip_suffix(":443").unwrap_or(host).to_ascii_lowercase();
    !host.contains('@') && [".blob.storage.azure.net", ".blob.core.windows.net"].iter().any(|end| host.ends_with(end))
}

/// The file behind a signed address. The address itself is a key, so no error names it.
async fn signed_file(url: &str) -> Result<String, String> {
    if !is_of_azure(url) {
        return Err(String::from("the address of the record is not one of Azure Storage"));
    }
    let https = HttpsConnectorBuilder::new().with_webpki_roots().https_only().enable_http1().build();
    let client: Client<_, Full<Bytes>> = Client::builder(TokioExecutor::new()).build(https);
    let request = Request::builder().method(Method::GET).uri(url).body(Full::new(Bytes::new())).map_err(|_| String::from("the address of the record is not valid"))?;
    let work = async {
        let answer = client.request(request).await.map_err(|_| String::from("the storage of Azure was not reached. A firewall may block *.blob.storage.azure.net"))?;
        if !answer.status().is_success() {
            return Err(format!("the storage of Azure refused the record ({})", answer.status().as_u16()));
        }
        let bytes = Limited::new(answer.into_body(), MAX_LOG_BYTES).collect().await.map_err(|_| String::from("the record is too long or was cut off"))?;
        Ok(String::from_utf8_lossy(&bytes.to_bytes()).into_owned())
    };
    tokio::time::timeout(Duration::from_secs(12), work).await.unwrap_or_else(|_| Err(String::from("the storage of Azure did not answer in time. A firewall may block *.blob.storage.azure.net")))
}

fn state_lines(own: &Value, view: &Value) -> Vec<String> {
    let text = |value: &Value| value.as_str().unwrap_or("").to_string();
    let mut lines: Vec<String> = view["statuses"].as_array().into_iter().flatten().map(|one| format!("state: {} {}", text(&one["code"]), text(&one["message"])).trim().to_string()).collect();
    let agent = view["vmAgent"]["statuses"][0]["displayStatus"].as_str();
    lines.push(format!("agent inside the machine: {}", agent.unwrap_or("does not report. The machine is off, did not start, or has no agent")));
    for one in view["extensions"].as_array().into_iter().flatten() {
        for status in one["statuses"].as_array().into_iter().flatten().filter(|s| text(&s["level"]).eq_ignore_ascii_case("error")) {
            let said = redact_untrusted_log_payload(&text(&status["message"])).sanitized;
            lines.push(format!("extension {} failed: {}", text(&one["name"]), said.chars().take(300).collect::<String>()));
        }
    }
    let boot = &own["properties"]["diagnosticsProfile"]["bootDiagnostics"];
    if boot["enabled"] != true {
        lines.push(String::from("boot diagnostics is OFF, so Azure keeps no record of a start. Switch it on with a managed storage account and start the machine again"));
    }
    lines
}

impl Reader<'_> {
    pub(super) async fn boot(&self, read: &Value) -> Result<Found, String> {
        let id = self.one_target(read, &["/virtualmachines/"], "a virtual machine").await?;
        let own = [id.clone()];
        let view = format!("{id}/instanceView?api-version={COMPUTE_API}");
        let (own, view) = tokio::join!(self.rows_by_id(&own, "properties"), self.get(&view));
        let (own, view) = (own?, view?);
        let own = own.first().cloned().unwrap_or_default();
        let mut found = Found { lines: state_lines(&own, &view), ..Found::default() };
        if own["properties"]["diagnosticsProfile"]["bootDiagnostics"]["enabled"] == true {
            let url = format!("{}{id}/retrieveBootDiagnosticsData?api-version={COMPUTE_API}&sasUriExpirationTimeInMinutes=5", self.base);
            let log = match send_arm_json(Method::POST, &url, self.token, None).await {
                Ok(answer) => match answer["serialConsoleLogBlobUri"].as_str() {
                    Some(url) => signed_file(url).await,
                    None => Err(String::from("Azure holds no record for this machine")),
                },
                Err(why) if why.contains("AuthorizationFailed") => Err(String::from("the record of the start needs the role Virtual Machine Contributor, which FDAI does not hold because it could also change the machine")),
                Err(why) => Err(format!("the record of the start was not read: {}", plain_error(&why, "").chars().take(200).collect::<String>())),
            };
            match log {
                Ok(text) => found.lines.extend(log_lines(&text)),
                Err(why) => found.notes.push(why),
            }
        }
        found.total = found.lines.len();
        Ok(found)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_the_last_start_counts_and_its_trouble_comes_first() {
        let log = "[ 0.0] Linux version 6.8\nKernel panic - old start\n\u{1b}[0;32m[ 0.0] Linux version 6.8\u{1b}[0m\r\n[ 1.0] mounted root with errors=remount-ro\n[ OK ] Started failed-check.service.\n[ 2.0] \u{1b}[1;31mFAILED\u{1b}[0m Failed to mount /data.\nYou are in emergency mode.\0\0\0";
        let lines = log_lines(log);
        assert_eq!(lines[0], "the record of the last start has 5 lines, 2 of them tell of trouble");
        assert_eq!(lines[1], "trouble: 2.0 FAILED Failed to mount /data.");
        assert!(lines.iter().all(|line| !line.contains("old start") && !line.contains('\u{1b}')), "{lines:?}");
        assert_eq!(lines.last().unwrap(), "end: You are in emergency mode.");
        assert!(log_lines("Linux version 6\nvm-a login: ")[1].contains("came up"));
    }

    #[test]
    fn only_storage_of_azure_is_opened() {
        assert!(is_of_azure("https://md-x.z31.blob.storage.azure.net:443/a/b.log?sig=x") && is_of_azure("https://boot.blob.core.windows.net/a"));
        for bad in ["http://boot.blob.core.windows.net/a", "https://example.com/.blob.core.windows.net", "https://a.blob.core.windows.net@example.com/x", "https://blob.core.windows.net.example.com/"] {
            assert!(!is_of_azure(bad), "{bad}");
        }
    }

    #[test]
    fn a_machine_without_a_record_says_how_to_get_one() {
        let lines = state_lines(&json!({"properties": {}}), &json!({"statuses": [{"code": "PowerState/running"}], "extensions": [{"name": "monitor", "statuses": [{"level": "Error", "message": "no disk"}]}]})).join("\n");
        assert!(lines.contains("boot diagnostics is OFF") && lines.contains("does not report") && lines.contains("extension monitor failed: no disk"), "{lines}");
    }
}
