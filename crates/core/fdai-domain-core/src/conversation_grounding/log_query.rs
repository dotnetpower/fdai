// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

//! A query of Log Analytics or Application Insights that a model wrote for one question. The service itself
//! can only read. This module keeps the query inside the one place it was sent to, away from outside
//! addresses, and away from the tables about persons.

const MAX_QUERY_CHARS: usize = 4000;

/// Functions that leave the place of the query, or that reach a table by a text.
const LEADS_OUT: [&str; 12] = [
    "workspace", "app", "resource", "adx", "arg", "cluster", "database", "table", "external_table", "materialized_view",
    "stored_query_result", "externaldata",
];
/// Plugins that only calculate. Others can call an address or run code.
const PLUGINS: [&str; 6] = ["bag_unpack", "pivot", "narrow", "autocluster", "basket", "diffpatterns"];
/// Sign-ins, mail and accounts of persons.
const PERSONS: [&str; 7] = ["signinlogs", "auditlogs", "officeactivity", "behavioranalytics", "useraccessanalytics", "userpeeranalytics", "cloudappevents"];
const PERSONS_START: [&str; 5] = ["aad", "email", "identity", "microsoftgraph", "intune"];

/// The query without the text between its quotes, in lower case, so that a word in a value is no operator.
/// In a text after `@` a backslash is a plain character. `None` when a quote stays open.
pub(super) fn outside_quotes(query: &str) -> Option<String> {
    let (mut out, mut quote, mut escaped, mut before) = (String::new(), None::<(char, bool)>, false, ' ');
    for c in query.chars() {
        match quote {
            Some(_) if escaped => escaped = false,
            Some((_, verbatim)) if c == '\\' && !verbatim => escaped = true,
            Some((q, _)) if c == q => {
                quote = None;
                out.push('\'');
            }
            Some(_) => {}
            None if c == '\'' || c == '"' => {
                quote = Some((c, before == '@'));
                out.push('\'');
            }
            None => out.extend(c.to_lowercase()),
        }
        before = c;
    }
    quote.is_none().then_some(out)
}

/// Binds a query to what may be read.
///
/// # Errors
/// Says in words what to correct.
pub(super) fn log_query(raw: &str) -> Result<String, String> {
    let query = raw.trim().trim_end_matches(';').trim_end();
    if query.is_empty() || query.len() > MAX_QUERY_CHARS || query.chars().any(|c| c.is_control() && !matches!(c, '\n' | '\r' | '\t')) {
        return Err(format!("the query must have 1 to {MAX_QUERY_CHARS} characters"));
    }
    let bare = outside_quotes(query).ok_or("a quote of the query is not closed")?;
    if bare.contains("//") || bare.contains('`') || bare.contains("~~~") || bare.split(';').any(|part| part.trim_start().starts_with('.')) {
        return Err(String::from("no comment, no text in backticks and no command is allowed"));
    }
    let is_word = |c: char| c.is_alphanumeric() || c == '_';
    let mut found: Vec<(&str, &str)> = Vec::new();
    let mut rest = bare.as_str();
    while let Some(start) = rest.find(is_word) {
        rest = &rest[start..];
        let end = rest.find(|c| !is_word(c)).unwrap_or(rest.len());
        let (word, after) = rest.split_at(end);
        found.push((word, after.trim_start()));
        rest = after;
    }
    for (at, (word, after)) in found.iter().enumerate() {
        if LEADS_OUT.contains(word) && after.starts_with('(') {
            return Err(format!("{word}() leads out of the target. Name the other place as the target of a read of its own"));
        }
        if matches!(*word, "externaldata" | "invoke" | "search" | "find" | "render") {
            return Err(format!("{word} is not available. Name the tables, and leave out how the result is drawn"));
        }
        if *word == "evaluate" && !found.get(at + 1).is_some_and(|(plugin, _)| PLUGINS.contains(plugin)) {
            return Err(format!("evaluate is only available with {}", PLUGINS.join(", ")));
        }
        if *word == "union" && after.split(['|', ';', ')']).next().unwrap_or("").contains('*') {
            return Err(String::from("union needs the names of its tables. Leave out query to see which tables hold data"));
        }
        if PERSONS.contains(word) || (PERSONS_START.iter().any(|start| word.starts_with(start)) && !after.starts_with(['=', ',', ')'])) {
            return Err(format!("{word} holds data about persons and is never read here"));
        }
    }
    Ok(query.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_query_that_only_reads_its_place_passes() {
        for good in [
            "requests | where success == false | summarize count() by name, resultCode | top 10 by count_",
            "let slow = AppRequests | where DurationMs > 1000; slow | summarize percentile(DurationMs, 95) by bin(TimeGenerated, 1h);",
            "ContainerAppConsoleLogs_CL | where Log_s has 'workspace(' and Log_s !has 'search *' | take 5",
            "union isfuzzy=true AppTraces, AppExceptions | extend share = 2 * 3",
            "KubePodInventory | extend app = 1 | project app, resource = _ResourceId, identity = 1",
            r"Syslog | where SyslogMessage matches regex @'C:\' | evaluate bag_unpack(x)",
        ] {
            assert_eq!(log_query(good).as_deref(), Ok(good.trim_end_matches(';')), "{good}");
        }
    }

    #[test]
    fn a_query_that_leads_elsewhere_is_refused_with_its_reason() {
        for bad in [
            "",
            "workspace('other').Heartbeat | take 1",
            "Heartbeat | union app ('x').requests",
            "externaldata(a:string)['https://example.com/x']",
            "table('SigninLogs') | take 1",
            "SigninLogs | take 1",
            "union AppTraces, AADServicePrincipalSignInLogs",
            "union withsource=T * | take 5",
            "search 'password'",
            "Heartbeat | evaluate http_request('https://example.com')",
            "Heartbeat // | x",
            ".show tables",
            "Heartbeat | where a == 'open",
            "Heartbeat | render timechart",
            // A backslash after `@` escapes nothing, so the text ends before the second table.
            r"Heartbeat | where a == @'\' | union SigninLogs | where b == ''",
        ] {
            assert!(log_query(bad).is_err(), "{bad}");
        }
    }
}
