---
title: Vulnerabilities in Running Software
---

# Vulnerabilities in Running Software

When a vulnerability becomes known for one version of a package, an operator needs to know which services use that version now.
This document describes how FDAI answers that for AKS, Container Apps, App Service, and virtual machines, and how it reads
untrusted content without being harmed by it.

> **Current state (checked 2026-12-31):** Implemented in the Console, Core, and the code analyzer, and tested against a
> temporary AKS cluster, container app, web apps, and virtual machines. It hasn't run in an installed Console yet.

## Design at a glance

| Question | Answer |
|----------|--------|
| What is read? | The names and versions of packages, and which program uses them. No file content, setting, or secret is kept. |
| When is it compared? | At the first reading, and again each time the vulnerability lists change. The image or machine isn't read again for that. |
| Who may read it? | Images: the managed identity of the Console, with the right to pull. Machines and web apps: a Console Owner approves each reading and uses their own Azure permission. |
| What if something can't be read? | It's shown as not checked, with the reason and the next step. It never counts as free of vulnerabilities. |

## Sources

| Service | Source | Approval |
|---------|--------|----------|
| AKS, Container Apps, container web apps | The image in the registry, by digest | No |
| Virtual machines | The software inventory of Defender for Cloud, when that plan is on | No |
| Virtual machines, Linux and Windows | A read-only script through Run Command | For each reading |
| App Service and Functions | A read-only command through the app's management endpoint | For each reading |
| Registry images | The results of Defender for Containers, when that plan is on | No |

The inventory of FDAI says which images run. A background task in the Console reads the ones that it doesn't know yet, one after
another. It asks once a day whether a tag points to a new image, and reads an image again after 30 days.

## What counts as a package

- **Operating system:** Debian, Ubuntu, Alpine, Azure Linux, and Red Hat packages.
- **.NET:** The files that a build leaves next to the program. A framework-dependent app is matched to the shared runtime that
  it starts with. For a self-contained or single-file app, the versions are read from inside the program file.
- **Java, Node.js, Python, Go, Rust:** Archives, installed modules, installed distributions, and the build information in
  program files.
- **Source of an image:** The repository and commit from the image labels or its signed build record, so a finding leads back to
  the code.
- **Code inside an image:** Python and JavaScript files are checked with the source rules as well.

## Isolation

An image or a list from a machine can be hostile. FDAI never starts anything from it. Two processes share the work:

1. The first process holds the registry permission. It downloads and passes on bytes, and doesn't unpack them.
2. The second process starts new for each image or list. Before it reads the first byte, it gives up its environment, network,
   file access, and the right to start programs. The Linux kernel ends the process at any other system call.

The second process has limits for memory, processor time, number of files, and unpacked size. Links and paths in an archive are
only names to it, because it can't open files. The first process accepts only a list in a fixed form with checked names, and
nothing else from the image is stored. If the isolation can't be set up, nothing is read, and the services are shown as not checked.

A process is used instead of a container because it works the same in every place where the Console runs, including Container Apps.

## Approval

The window for reading a machine names the targets, shows the script, and says what is read and what isn't. After the approval:

- The request is recorded before the script runs, with the person, the time, and the targets.
- The Console accepts only its own script, only for approved targets, and only for six hours.
- The approval covers one reading. The next one needs a new approval.

A missing right to pull images appears on the screen for permissions of FDAI, where an administrator can grant it for that one
registry. A registry that is closed to the network of the Console is a different reason, because a role doesn't help there.

## Where the result appears

- **Rules, Vulnerabilities, Running services:** Search for a CVE number or a package with its version, such as
  `ASP.NET Core 8.0.1`. The answer lists the services with subscription and resource group, the fixed version, and what wasn't checked.
- **Detail of a vulnerability:** The services that use it.
- **Vulnerability map:** Images, machines, and web apps with what to change. A check stores its 350 worst
  findings. When there are more, the map says how many there are in total and that only the worst are drawn.
- **Chat:** The same data, with the same note about services that weren't checked.

API: `GET /api/v1/governance/security/services`, with `find` for a search.

## Limits

- Instances of virtual machine scale sets, and machines that are off, aren't read.
- A disk snapshot isn't used. A machine without a working agent stays unchecked.
- Functions on the Flex Consumption plan can't be read from inside.
- Windows updates aren't compared. Use Azure Update Manager or Defender for Servers.
- Libraries that are compiled into a C or C++ program without a record can't be found by any package list.
- Container Apps report the tag of an image and not its digest, so a tag that moved is seen at the next daily check.

## Implementation tracking

### Status

| Scope | State | Evidence |
|-------|-------|----------|
| Isolated reader | implemented | `cargo test -p analyzer-image` and hostile images: compression bomb, path traversal, links, EICAR text |
| Running images | implemented | Three vulnerable apps on a temporary AKS cluster were found without a request |
| Machines and web apps after an approval | implemented | Two web apps and two machines, `console_rs/tests/log_setup_browser.check.cjs` |
| Defender inventory and registry results | implemented | Queries ran against Azure. No row for registry images was available to test with |
| Installed Console | not started | Needs a release with this change |

### Remaining work

- [ ] Run the reader in an installed Console on Container Apps and on AKS, and confirm that the isolation check passes there.
- [ ] Read instances of virtual machine scale sets, or state the coverage through their image.

## Related docs

| To learn about | Read |
|----------------|------|
| Issues, priorities, and decisions | [Code Security Findings](code-security-findings.md) |
| Scans of source code | [Code Security Scanning](code-security-scanning.md) |
