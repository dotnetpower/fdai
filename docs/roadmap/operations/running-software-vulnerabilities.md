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
| What if several Consoles run? | One of them downloads the lists and compares. The others show its results, so the numbers are the same everywhere. |
| Who may read it? | Images: the managed identity of the Console, with the right to pull. Machines and web apps: a Console Owner approves each reading and uses their own Azure permission. |
| What if something can't be read? | It's shown as not checked, with the reason and the next step. It never counts as free of vulnerabilities. |

## Several Consoles

Container Apps and AKS can run more than one Console at a time, and each one has its own disk. One Console holds a lease in the
database. Only this Console downloads the vulnerability lists, reads images, and compares. When it gives no sign for two minutes,
another one takes over.

- **Fewer lists never replace a result.** Each result names the lists that it was compared with. A Console that has fewer or
  older lists downloads the missing ones first. When the packages changed, lists of the same kinds are enough. A result older than 14 days is replaced in any case.
- **The content decides.** Lists that were downloaded at another time but hold the same entries count as the same, so nothing is
  compared again.
- **Waiting is not zero.** While a list is missing, the service shows "Not compared yet". When the address of the lists is
  blocked, the screen names the address and links to the settings.
- **A firewall that opens later needs no restart.** When no address of a list answers, the download is tried again every
  15 minutes on the first day and then every hour. The settings show the next time and have a button to download at once.

The same Console scans the repositories on their schedule. The other regular jobs have a lease of their own
(`shared_work`): reports by mail, documents of repositories, the retention of conversations, sign-in logs, external exposure,
and the speed of the AI models. The other Consoles show the saved results of these jobs. The public lists of Microsoft, CISA, and NVD are kept in
memory, so each Console loads them again right after the scheduled run.

## Sources

| Service | Source | Approval |
|---------|--------|----------|
| AKS, Container Apps, container web apps | The image in the registry, by digest | No |
| Virtual machines | The software inventory of Defender for Cloud, when that plan is on | No |
| Virtual machines, Linux and Windows | A read-only script through Run Command | For each reading |
| Virtual machine scale sets | The same script in every running instance, eight at a time | For each reading |
| Virtual machines that are off, or whose agent doesn't answer | A copy of the disks, read on a temporary machine | For each reading, one machine at a time |
| App Service and Functions | A read-only command through the app's management endpoint | For each reading |
| Functions on the Flex Consumption plan | The files of the app through the function host | For each reading |
| Registry images | The results of Defender for Containers, when that plan is on | No |

The inventory of FDAI says which images run. A background task in the Console reads the ones that it doesn't know yet, one after
another. It asks once a day whether a tag points to a new image, and reads an image again after 30 days.
A registry that can't be reached is asked again after 15 minutes, a missing permission is checked again after an hour, and any
other failure is tried again after six hours.

## What counts as a package

- **Operating system:** Packages of Debian, Ubuntu, Alpine, Azure Linux, Red Hat Enterprise Linux, Rocky Linux, AlmaLinux,
  SUSE Linux Enterprise, and openSUSE Leap. On a machine, the running kernel is compared too. In a container it isn't, because
  a container uses the kernel of its host.
- **Red Hat and SUSE:** A machine that stays on an older minor release is compared with the update for that release, and a
  module only with updates of the same version. The Console downloads these lists when it first meets such a system.
- **Windows:** The builds of Windows, .NET Framework, and SQL Server are compared with the build that removes each
  vulnerability. The list comes from the CVE records that Microsoft wrote.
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

## Copy of the disks

A machine that is off can't run a script, and FDAI doesn't start it. After an approval for that one machine, the Console works
with the permission of the approving person:

1. It creates a resource group of its own, `rg-fdai-read-<key>`, in the subscription of the machine. A copy of the operating
   system disk and of up to three data disks goes there, and one small machine. The original disks don't change.
2. The small machine has no public address, no identity, no way in, and no way out: no route, no name resolution, and rules that
   refuse all traffic. Export of the copied disks is off.
3. It mounts the copy as read-only, starts nothing from it, and returns the same list as the script for a running machine. The
   isolated process reads that list.
4. The resource group is deleted, also after a failure. Only the answer of Azure that the group no longer exists counts as
   deleted, and this is recorded too. A group that is left behind stays visible on the screen, with a button to delete it.

A disk that is locked with a key inside the machine can't be read, and the reason says so. When a data disk can't be copied, the
operating system disk is still read, and the service is shown as checked in part.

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

- A scale set or an app that is off isn't read. A new instance of a scale set needs a new approval.
- A copy of the disks needs the Contributor role of the approving person on the subscription. A policy that refuses the temporary
  machine stops the reading, and the service stays not checked.
- The packages that the platform itself adds to a function aren't visible, so such a function is checked in part.
- For Red Hat, Rocky Linux, AlmaLinux, and SUSE, only vulnerabilities that already have an update are known. Products on top of
  the operating system, such as OpenShift or Satellite, aren't compared, and neither is openSUSE Tumbleweed.
- Other Windows programs without a public record of their versions aren't compared.
- Libraries that are compiled into a C or C++ program without a record can't be found by any package list.
- Container Apps report the tag of an image and not its digest, so a tag that moved is seen at the next daily check.

## Implementation tracking

### Status

| Scope | State | Evidence |
|-------|-------|----------|
| Isolated reader | implemented | `cargo test -p analyzer-image` and hostile images: compression bomb, path traversal, links, EICAR text |
| Running images | implemented | Three vulnerable apps on a temporary AKS cluster were found without a request |
| Machines and web apps after an approval | implemented | Two web apps and two machines, `console_rs/tests/log_setup_browser.check.cjs` |
| Scale sets, Flex Consumption functions, updates of Windows, kernels of Ubuntu | implemented | A set of two instances, one function, and a Windows Server machine |
| Copy of the disks | implemented | Ubuntu, Red Hat, and Windows machines that were off |
| Packages of Red Hat, Rocky Linux, AlmaLinux, and SUSE | implemented | Six public images, compared with a second scanner. Each difference was traced to the list of the publisher |
| Isolation on the platforms of the Console | implemented | The check of the reader passed as a container on Container Apps and on AKS, with the restricted settings of the installation |
| Several Consoles | implemented | `one_worker` tests, and three Consoles on one database: different lists, one stopped, one added. The numbers stayed the same. For the regular jobs, `shared_work` tests and two Consoles on one test database: a due report was delivered once, twice without the lease, and the other Console took over when the working one stopped |
| Defender inventory and registry results | implemented | Queries ran against Azure. No row for registry images was available to test with |
| Installed Console | not started | Needs a release with this change |

### Remaining work

- [ ] Read an image and a machine from an installed Console on Container Apps and on AKS.
- [ ] Check an installed Console with several replicas on Azure.
- [ ] Test the copy of the disks from an installed Console, where the browser of the approving person calls Azure.

## Related docs

| To learn about | Read |
|----------------|------|
| Issues, priorities, and decisions | [Code Security Findings](code-security-findings.md) |
| Scans of source code | [Code Security Scanning](code-security-scanning.md) |
