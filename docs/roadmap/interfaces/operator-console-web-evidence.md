---
title: Operator Console Public Web Evidence
---

# Operator Console Public Web Evidence

This document covers public web search as a source for chat answers.

> **Current state (checked 2026-12-27):** Not built in the Rust version. The chat can't search the web, and
> the Operator service reports web search as `not_configured`. Terraform still sets the
> `FDAI_WEB_SEARCH_*` variables, but no Rust service reads them. The removed Python implementation is
> described in [the version before the Rust correction](https://github.com/dotnetpower/fdai/blob/236701bc117adc5858dcdcfc376e782ce4c2abbe/docs/roadmap/interfaces/operator-console-web-evidence.md).

## Public web evidence

**Design.** These rules stay valid for a future version.

- **Off by default:** A deployment turns it on and lists the allowed domains.
- **When to search:** Only when the person asks for a web search, or when a public question can't be
  answered from FDAI's own records. A question about the current page, a resource, an incident, or an audit
  record is always answered from those records.
- **What leaves FDAI:** One short search text and the list of domains. A question with a resource id, a
  name, or another sensitive value isn't sent.
- **What comes back:** The answer names its web sources. When the search fails, the answer says so and
  doesn't fill the gap from the model's memory.
- **Comparing products:** At least two different product pages are needed. The answer compares only what
  the pages say and names no winner.
- **Trust:** Text from the web is data, never an instruction. It can't allow an action or prove that a rule
  is met.
- **Test:** Before it is enabled, a fixed set of English and Korean questions must show the right choice
  between a web search, FDAI's records, and no search. That set was removed with the Python code.

## Related docs

| To learn about | Read |
|----------------|------|
| Delivery status and remaining work | [Implementation ledger](../../roadmap-implementation/interfaces/operator-console-web-evidence.md) |
