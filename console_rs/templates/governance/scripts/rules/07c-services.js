// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

    // What runs right now, whether its software was checked, and which services use a package or have a vulnerability.
    // A service that nobody could look into is never shown as free of problems.
    const SV_KIND = [
      [/^kubernetes\./, () => "AKS"], [/container-app-job/, () => T("Container Apps 작업", "Container Apps job")], [/container-app/, () => "Container Apps"],
      [/function/, () => "Functions"], [/web-app/, () => "App Service"], [/scale-set/, () => "VM Scale Sets"], [/vm|virtual-machine/, () => "VM"],
    ];
    const svKind = (s) => SV_KIND.find(([re]) => re.test(s.type))?.[1]() || T("리소스", "Resource");
    const svWhere = (s) => [s.cluster ? `${s.cluster} / ${s.namespace}` : s.group, s.subscription].filter(Boolean).join(" · ");
    /** Why something is open: [in a few words, one sentence, what to do]. */
    const SV_WHY = {
      needs_approval: [["관리자 승인 필요", "Needs an administrator's approval"], ["안에 설치된 프로그램을 읽으려면 관리자의 승인이 필요합니다.", "An administrator has to allow reading the installed programs."], ["승인하면 이 대상에서만 프로그램 목록을 한 번 읽습니다. 설정이나 파일은 바꾸지 않습니다.", "After the approval the list of programs is read once, only here. No setting and no file is changed."]],
      no_permission: [["레지스트리 권한 없음", "No permission for the registry"], ["FDAI에 이 이미지를 읽을 권한이 없습니다.", "FDAI has no permission to read this image."], ["콘솔의 관리 ID에 레지스트리의 AcrPull 권한을 주세요. 그러면 한 시간쯤 뒤 자동으로 다시 읽습니다.", "Give the managed identity of the Console the AcrPull role on the registry. It is then read again by itself after about an hour."]],
      registry_closed: [["레지스트리 방화벽에 막힘", "Blocked by the registry firewall"], ["레지스트리의 방화벽이 콘솔의 접속을 막았습니다.", "The firewall of the registry blocks the Console."], ["레지스트리와 연결된 가상 네트워크에서 콘솔을 실행하거나, 레지스트리 방화벽에서 콘솔의 주소를 허용하세요. 연결되면 자동으로 다시 읽습니다.", "Run the Console in a virtual network that is connected to the registry, or allow the address of the Console in the registry firewall. Once it is connected, the image is read again by itself."]],
      sign_in: [["레지스트리 로그인 실패", "Sign-in to the registry failed"], ["이 레지스트리에 로그인하지 못했습니다.", "The sign-in to this registry failed."], ["외부 레지스트리의 이미지는 Azure Container Registry로 가져와서 쓰면 확인할 수 있습니다.", "Import the image of an outside registry into Azure Container Registry, then it can be checked."]],
      not_found: [["레지스트리에 이미지 없음", "Image is gone from the registry"], ["실행 중인 이미지가 레지스트리에서 지워졌습니다.", "The running image was deleted from its registry."], ["레지스트리에 있는 이미지로 다시 배포하세요.", "Deploy again with an image that is in the registry."]],
      unreachable: [["레지스트리에 연결 못 함", "Registry not reachable"], ["콘솔에서 이 레지스트리에 연결하지 못했습니다.", "The Console could not connect to this registry."], ["레지스트리의 방화벽과 프라이빗 엔드포인트, 콘솔의 네트워크를 확인하세요. 연결되면 15분쯤 뒤 자동으로 다시 읽습니다.", "Check the firewall and the private endpoint of the registry and the network of the Console. Once it is connected, the image is read again by itself after about 15 minutes."]],
      too_large: [["너무 큼", "Too large"], ["안전하게 읽을 수 있는 크기를 넘었습니다.", "It is larger than what can be read safely."], ["이미지를 작게 나누거나 다른 검사 도구로 확인하세요.", "Make the image smaller or check it with another tool."]],
      not_readable: [["읽을 수 없는 형식", "Format not readable"], ["이미지나 목록이 손상됐거나 지원하지 않는 형식입니다.", "The image or list is damaged or has a format that is not supported."], ["이미지를 다시 만들어 배포하거나 다른 검사 도구로 확인하세요.", "Build and deploy the image again, or check it with another tool."]],
      timeout: [["시간 초과", "Took too long"], ["정해진 시간 안에 읽지 못했습니다.", "It could not be read in the allowed time."], ["FDAI가 자동으로 다시 시도합니다.", "FDAI tries again by itself."]],
      isolation: [["격리 실행 불가", "No isolation available"], ["이 콘솔에서는 이미지를 격리해 읽을 수 없어 열지 않았습니다.", "This Console cannot read images in isolation, so none was opened."], ["콘솔이 실행되는 환경의 보안 설정을 확인하세요.", "Check the security settings of the place where the Console runs."]],
      no_analyzer: [["분석기 없음", "Analyzer is missing"], ["이 콘솔에 분석기가 없습니다.", "This Console has no analyzer."], ["콘솔을 최신 버전으로 업데이트하세요.", "Update the Console to the latest version."]],
      vm_stopped: [["VM이 꺼져 있음", "VM is off"], ["읽을 때 VM이 꺼져 있었습니다.", "The VM was off when it was read."], ["승인하면 VM을 켜지 않고 디스크 사본에서 읽습니다.", "After an approval it is read from a copy of its disks. The VM is not started."]],
      disk_locked: [["디스크가 암호화됨", "Disk is encrypted"], ["디스크 사본이 암호화되어 있어 읽지 못했습니다.", "The copy of the disk is encrypted, so it was not read."], ["VM을 켠 뒤 다시 승인하세요.", "Start the VM, then approve again."]],
      copy_failed: [["디스크 사본을 만들지 못함", "Disks could not be copied"], ["디스크 사본을 읽을 임시 환경을 만들지 못했습니다.", "The temporary environment for the copy of the disks could not be made."], ["VM을 켠 뒤 다시 승인하세요.", "Start the VM, then approve again."]],
      data_disks_unread: [["일부 데이터 디스크를 읽지 못함", "Some data disks not read"], ["복사하거나 열 수 없는 데이터 디스크가 있어 그 안의 프로그램은 모릅니다.", "Some data disks could not be copied or opened, so the programs on them are not known."], ["VM을 켠 뒤 다시 승인하면 모두 읽습니다.", "Start the VM and approve again to read all of them."]],
      vm_busy: [["다른 명령 실행 중", "Another command is running"], ["읽을 때 VM에서 다른 명령이 실행 중이었습니다.", "Another command was running in the VM."], ["잠시 후 다시 승인하세요.", "Approve again later."]],
      vm_agent: [["VM 에이전트 응답 없음", "VM agent does not answer"], ["VM 안의 Azure 에이전트가 응답하지 않았습니다.", "The Azure agent in the VM did not answer."], ["승인하면 디스크 사본에서 읽습니다.", "After an approval it is read from a copy of its disks."]],
      not_supported: [["지원하지 않는 요금제", "Plan not supported"], ["이 요금제에서는 앱 안을 읽을 수 없습니다.", "The inside of an app cannot be read on this plan."], ["앱의 코드 저장소를 등록해 확인하세요.", "Register the code repository of the app to check it."]],
      scale_set: [["인스턴스 목록을 기다림", "Waiting for the instances"], ["이 확장 집합에 어떤 인스턴스가 있는지 아직 수집하지 않았습니다.", "The instances of this scale set were not collected yet."], ["FDAI가 한 시간마다 자동으로 수집합니다.", "FDAI collects them by itself every hour."]],
      instances_unread: [["읽지 않은 인스턴스 있음", "Some instances were not read"], ["새로 생겼거나 아직 읽지 않은 인스턴스가 있습니다.", "Some instances are new or were not read yet."], ["다시 승인하면 읽지 않은 인스턴스부터 읽습니다.", "Approve again. The instances that were not read come first."]],
      image_unknown: [["이미지 이름 모름", "Image not known"], ["어떤 이미지를 실행하는지 기록이 없습니다.", "It is not recorded which image it runs."], ["다음 리소스 수집 뒤에도 그대로면 FDAI의 읽기 권한을 확인하세요.", "If this stays after the next collection, check the read permission of FDAI."]],
      waiting: [["확인 차례를 기다림", "Waiting to be checked"], ["아직 확인할 차례가 되지 않았습니다.", "Its turn has not come yet."], ["FDAI가 자동으로 확인합니다.", "FDAI checks it by itself."]],
      not_compared: [["목록과 비교 전", "Not compared yet"], ["읽었지만 취약점 목록과 아직 비교하지 않았습니다.", "It was read, but not compared with the vulnerability lists yet."], ["FDAI가 자동으로 비교합니다.", "FDAI compares it by itself."]],
      old: [["읽은 지 30일 넘음", "Read more than 30 days ago"], ["읽은 지 30일이 넘어 그 뒤에 바뀐 프로그램은 모릅니다.", "It was read more than 30 days ago. What changed since then is not known."], ["다시 승인해 새로 읽으세요.", "Approve again to read it anew."]],
      newest_unread: [["새 상태를 읽지 못함", "Newest state not read"], ["마지막에 읽지 못해 이전 결과를 보여 줍니다.", "The last attempt failed, so the earlier result is shown."], ["FDAI가 자동으로 다시 시도합니다.", "FDAI tries again by itself."]],
      nothing_known: [["알아볼 수 있는 패키지 없음", "No known package inside"], ["프로그램은 있지만 어떤 라이브러리로 만들었는지 기록이 없습니다.", "There is a program, but no record of the libraries in it."], ["빌드할 때 SBOM을 만들거나 코드 저장소를 등록하면 확인할 수 있습니다.", "Create an SBOM during the build, or register the code repository."]],
      program_unread: [["일부 프로그램을 읽지 못함", "Some programs not read"], ["너무 크거나 압축된 프로그램 파일은 안을 불러오지 못했습니다.", "Program files that are too large or packed were not read inside."], ["코드 저장소를 등록하면 그 프로그램의 패키지도 확인합니다.", "Register the code repository to check the packages of these programs too."]],
      names_refused: [["이름이 잘못된 패키지 있음", "Packages with a strange name"], ["이름이 규칙에 맞지 않는 패키지는 비교하지 않았습니다.", "Packages whose names break the rules were not compared."], ["이미지를 만든 곳에서 그 패키지를 확인하세요.", "Look at these packages where the image is built."]],
      part_unread: [["일부만 읽음", "Only a part was read"], ["크기 제한이나 손상 때문에 일부를 읽지 못했습니다.", "A part was not read because of its size or damage."], ["이미지를 작게 만들거나 다른 검사 도구로 확인하세요.", "Make the image smaller or check it with another tool."]],
      containers_inside: [["VM 안에 컨테이너 있음", "Containers inside the VM"], ["VM 안에서 직접 실행하는 컨테이너는 확인하지 않았습니다.", "Containers that the VM runs by itself were not checked."], ["그 이미지를 코드 보안 화면에 등록해 확인하세요.", "Register these images on the code security screen."]],
      jars_by_name: [["Java 파일을 이름으로만 확인", "Java files known by name only"], ["일부 Java 라이브러리는 파일 이름으로만 버전을 확인했습니다.", "The version of some Java libraries comes from the file name only."], ["중요한 앱은 코드 저장소를 등록해 확인하세요.", "Register the code repository of important apps."]],
      names_from_defender: [["Defender 목록으로만 확인", "Known from Defender only"], ["Defender가 준 목록에는 앱이 직접 가져온 라이브러리가 없습니다.", "The list of Defender does not contain the libraries that an app brings along."], ["관리자가 승인하면 FDAI가 앱의 라이브러리까지 읽습니다.", "After an approval FDAI reads the libraries of the apps too."]],
      platform_runtime: [["Azure가 관리하는 런타임", "Runtime managed by Azure"], ["런타임은 Azure가 업데이트합니다. 정확한 버전을 모두 알 수는 없습니다.", "Azure updates the runtime. Its exact version is not always known."], ["앱에 들어 있는 라이브러리의 결과를 확인하세요.", "Look at the results for the libraries of the app."]],
      windows_updates: [["Windows 업데이트 확인 못 함", "Windows updates not checked"], ["설치된 Windows, .NET Framework, SQL Server 가운데 버전을 알 수 없거나 목록에 없는 것이 있습니다.", "A version of Windows, .NET Framework or SQL Server is not known or not in the list."], ["다시 승인해 새로 읽거나, Azure Update Manager에서 확인하세요.", "Approve again to read it anew, or look at Azure Update Manager."]],
      windows_list_old: [["Windows 업데이트 목록이 오래됨", "List of Windows updates is old"], ["목록이 45일보다 오래되어 최근 업데이트로 고친 취약점은 모릅니다.", "The list is older than 45 days, so vulnerabilities fixed by recent updates are not known."], ["취약점 목록을 새로 받으세요.", "Get the vulnerability lists again."]],
      programs_uncompared: [["일부 설치 프로그램은 비교 못 함", "Some installed programs not compared"], ["Microsoft Edge처럼 따로 설치한 프로그램은 비교할 취약점 목록이 없습니다.", "There is no vulnerability list for programs with their own installer, such as Microsoft Edge."], ["Defender for Servers로 확인하세요.", "Check them with Defender for Servers."]],
      kernel_unlisted: [["커널을 비교하지 못함", "Kernel not compared"], ["실행 중인 커널은 지원이 끝났거나 취약점 목록에 없습니다.", "The running kernel is no longer supported or not in the vulnerability list."], ["커널을 업데이트하고 VM을 다시 시작한 뒤 다시 승인하세요.", "Update the kernel, restart the VM, then approve again."]],
      list_missing: [["취약점 목록 없음", "Vulnerability list missing"], ["일부 패키지는 비교할 취약점 목록이 없습니다.", "There is no vulnerability list for some packages."], ["취약점 목록을 받으세요.", "Get the vulnerability list."]],
      release_missing: [["운영체제 버전이 목록에 없음", "OS version not in the list"], ["이 운영체제 버전은 취약점 목록에 없습니다.", "The vulnerability list does not have this version of the operating system."], ["지원하는 운영체제 버전으로 바꾸세요.", "Move to a supported version of the operating system."]],
      packages_unread: [["OS 패키지를 읽지 못함", "OS packages not read"], ["운영체제의 패키지 목록을 읽지 못했습니다.", "The packages of the operating system were not read."], ["다른 검사 도구로 확인하세요.", "Check it with another tool."]],
      lists_coming: [["비교 대기", "Not compared yet"], ["취약점 목록을 받는 중이라 아직 비교하지 못했습니다.", "The vulnerability list is being downloaded, so nothing was compared yet."], ["목록을 받으면 FDAI가 자동으로 비교합니다.", "FDAI compares it by itself when the list has arrived."]],
      lists_blocked: [["취약점 목록 주소가 막힘", "Address of the vulnerability list is blocked"], ["취약점 목록을 받는 주소에 연결하지 못해 비교하지 못했습니다.", "The address of the vulnerability list could not be reached, so nothing was compared."], ["방화벽에서 osv-vulnerabilities.storage.googleapis.com (443)을 허용하거나, Lifecycle Hub의 업데이트 화면에서 취약점 데이터를 받으세요. 허용한 뒤에는 한 시간 안에 자동으로 다시 받고, 목록 받기 설정에서 바로 받을 수도 있습니다.", "Allow osv-vulnerabilities.storage.googleapis.com (443) in the firewall, or receive the vulnerability data on the update page of the Lifecycle Hub. Once it is allowed, the list comes by itself within an hour, or at once from the list settings."]],
      no_list: [["취약점 목록 없음", "No vulnerability list"], ["비교할 취약점 목록이 아직 없습니다.", "There is no vulnerability list to compare with yet."], ["취약점 목록을 받으세요.", "Get the vulnerability list."]],
    };
    const svWhy = (code) => SV_WHY[code] || [["확인 못 함", "Not checked"], ["이유가 기록되지 않았습니다.", "The reason was not recorded."], ["FDAI가 자동으로 다시 시도합니다.", "FDAI tries again by itself."]];
    const SV_LISTS = "/settings/environment?view=vulnerability-data", SV_RIGHTS = "/settings/iam?tab=identities";
    const svApprove = (key) => `/setup/logs?item=software${key ? `&scope=&plan=${encodeURIComponent(key)}` : ""}&lang=${isEn() ? "en" : "ko"}`;
    const svLink = (href, label, main, window_) => `<a class="rx-btn${main ? " is-main" : ""}" href="${esc(href)}"${window_ ? ' target="fdai-log-setup"' : ""}>${label}</a>`;
    /** The button that closes an open point, when there is one. */
    const svAct = (code, key) => (["needs_approval", "instances_unread", "old", "vm_stopped", "vm_busy", "vm_agent", "disk_locked", "copy_failed", "data_disks_unread", "names_from_defender", "windows_updates", "kernel_unlisted"].includes(code) ? svLink(svApprove(key), T("승인하고 읽기", "Approve and read"), true, true)
      : code === "no_permission" ? svLink(SV_RIGHTS, T("부족한 권한 보기", "Show missing permissions"), true)
        : ["lists_blocked", "list_missing", "no_list", "windows_list_old"].includes(code) ? svLink(SV_LISTS, T("목록 받기 설정", "List settings"), true)
          : code === "nothing_known" || code === "program_unread" || code === "containers_inside" || code === "not_supported" ? svLink("/operations/code-security", T("코드 보안 열기", "Open code security")) : "");

    /** The runtimes under the name that people know. The name of the lists stays in the detail. */
    const SV_NAME = [[/^Microsoft\.AspNetCore\.App\.Runtime\..*/, "ASP.NET Core"], [/^Microsoft\.NETCore\.App\.Runtime\..*/, ".NET"], [/^Microsoft\.WindowsDesktop\.App\.Runtime\..*/, ".NET Desktop"]];
    const svName = (name) => SV_NAME.reduce((text, [re, plain]) => text.replace(re, plain), name || "");
    const svRow = (s) => ({ id: `sv:${s.id}`, pane: "service", raw: s, title: s.name, icon: azIcon(s.type, s.id, s.name) || GENERIC });
    const SV_NO_LIST = ["lists_coming", "lists_blocked", "list_missing", "no_list", "not_compared"];
    /** One line of the list. What is open stands before what was found. */
    function svLine(s) {
      const open = s.state !== "checked" && s.reasons.length ? tx(svWhy(s.reasons[0])[0]) : "";
      return { ...svRow(s), why: [svKind(s), svWhere(s), s.state === "partly" ? open : ""].filter(Boolean).join(" · "),
        state: s.state === "unchecked" ? T("확인 못 함", "Not checked") : s.vulnerabilities ? cveN(s.vulnerabilities) : SV_NO_LIST.includes(s.reasons[0]) ? T("비교 대기", "Not compared yet") : s.state === "partly" ? T("일부만 확인", "Partly checked") : T("취약점 없음", "None found") };
    }
    /** One line of an answer: the package that makes it a hit. */
    function svHit(s) {
      const found = s.parts.flatMap((p) => p.packages), one = found[0], more = new Set(found.map((k) => `${svName(k.name)} ${k.version}`)).size - 1;
      const name = one?.name ? `${svName(one.name)} ${one.version}` : T("Defender가 알림", "Reported by Defender");
      return { ...svRow(s), why: [`${name}${more > 0 ? T(` 외 ${num(more)}개`, ` and ${num(more)} more`) : ""}`, svKind(s), svWhere(s)].filter(Boolean).join(" · "),
        state: s.off ? T("꺼져 있음", "Off") : one?.fixed ? T(`${one.fixed}에서 수정`, `Fixed in ${one.fixed}`) : one?.vulnerabilities?.length ? T("취약함", "Vulnerable") : T("사용 중", "In use") };
    }
    /** Views ask for this while they are drawn, so a failed answer is not asked again before "try again". */
    const needServices = async () => st.err.services || load("services", async () => { st.sv = await read(`${GOV}security/services`); }, "vuln");
    let svRun = 0;
    /** Looks for a package or a vulnerability in everything that was read. */
    async function findServices() {
      const text = st.rq.trim(), run = ++svRun;
      if (text.length < 2) { st.svFind = null; return draw(); }
      st.svFind = { find: text, wait: true };
      draw();
      let answer;
      try { answer = await read(`${GOV}security/services?find=${encodeURIComponent(text)}`); } catch (e) { answer = { find: text, failed: e.code !== "nothing_to_find" }; }
      if (run !== svRun) return undefined;
      st.svFind = answer;
      if (st.open && !st.sv) await needServices();
      return redraw("vuln");
    }
    const SV_FIRST = 30;
    function svSection(key, title, rows, more = "") {
      if (!rows.length) return "";
      const all = st.all[`s:sv-${key}`] || rows.length <= SV_FIRST + 3, shown = all ? rows : rows.slice(0, SV_FIRST).concat(rows.slice(SV_FIRST).filter((o) => o.id === st.open));
      return `<h3 class="rx-h">${title} <small>${num(rows.length)}</small></h3>${more}${box(shown, "ops")}${all ? "" : `<button type="button" class="sh-more" data-sheet-more="sv-${key}">${T(`${num(rows.length - shown.length)}개 더 보기`, `Show ${num(rows.length - shown.length)} more`)}</button>`}`;
    }
    const svFold = (key, title, rows) => (rows.length ? `<details class="sv-fold" data-keep="sv-${key}"${rows.some((o) => o.id === st.open) ? " open" : ""}><summary>${title} ${num(rows.length)}</summary>${box(rows, "ops")}</details>` : "");
    /** The unchecked services by reason, each with the one thing that helps. */
    function svOpen(rows, key) {
      const by = new Map();
      rows.forEach((s) => { const code = s.reasons[0] || ""; by.set(code, [...(by.get(code) || []), s]); });
      return [...by].sort((a, b) => b[1].length - a[1].length).map(([code, list]) => {
        const words = svWhy(code), act = svAct(code);
        return svSection(`${key}-${code}`, tx(words[0]), list.map((s) => ({ ...svLine(s), state: "" })), `<div class="sv-todo"><p>${tx(words[2])}</p>${act}</div>`);
      }).join("");
    }
    const svPlace = (s, words) => words.every((w) => `${s.name} ${svWhere(s)} ${svKind(s)} ${s.type} ${(s.parts || []).map((p) => p.image || "").join(" ")}`.toLowerCase().includes(w));
    /** Temporary resources of a disk copy that nobody has seen deleted. They cost money and hold a copy of a disk. */
    const leftCopies = (d) => (d.copies_left || []).map((c) => `<div class="sv-todo"><p>${T(`${esc(c.name)}의 디스크 사본을 읽으려고 만든 리소스 그룹 ${esc(c.group)}이 지워졌는지 확인되지 않았습니다. 구독: ${esc(c.subscription)}`, `It is not confirmed that the resource group ${esc(c.group)}, made to read a copy of the disks of ${esc(c.name)}, is deleted. Subscription: ${esc(c.subscription)}`)}</p>${svLink(`${svApprove(c.key)}&do=undo`, T("확인하고 지우기", "Check and delete"), true, true)}</div>`).join("");
    /** Without the lists no number below is complete, so this stands above the services. */
    const svBlocked = (d) => (d.lists?.problem === "addresses_unreachable" && d.services.some((s) => s.reasons.includes("lists_blocked")) ? `<div class="sv-todo"><p><b>${tx(svWhy("lists_blocked")[0])}</b><br>${tx(svWhy("lists_blocked")[2])}</p>${svAct("lists_blocked")}</div>` : "");
    function servicesView() {
      needServices();
      const title = T("실행 중인 서비스", "Running services"), d = st.sv;
      if (!d) return hero(title) + vulnViews() + (st.err.services ? failed() : skel);
      const f = st.f, own = d.services.filter((s) => !s.off && !s.of_platform), n = (state) => own.filter((s) => s.state === state).length, hit = own.filter((s) => s.vulnerabilities).length;
      const says = [hit ? T(`취약점이 있는 서비스 ${num(hit)}개`, `${many(hit, "service")} with vulnerabilities`) : "", n("partly") ? T(`일부만 확인 ${num(n("partly"))}개`, `${num(n("partly"))} partly checked`) : "", d.unread_clusters.length ? T(`안을 읽지 못한 AKS ${num(d.unread_clusters.length)}개`, `${many(d.unread_clusters.length, "AKS cluster")} not read`) : ""].filter(Boolean).join(" · ");
      const open = n("unchecked");
      const head = hero(!own.length ? title : open ? T(`서비스 ${num(own.length)}개 중 <b>${num(open)}개</b>는 확인 못 함`, `<b>${num(open)}</b> of ${many(own.length, "service")} not checked`) : T(`실행 중인 서비스 <b>${num(own.length)}개</b> 확인`, `<b>${num(own.length)}</b> running ${own.length === 1 ? "service" : "services"} checked`), says) + wholeEstate() + vulnViews();
      const kinds = [...new Set(d.services.map(svKind))].sort();
      const tools = `${svBlocked(d)}${leftCopies(d)}<div class="sv-find">${bar(segment(T("상태", "State"), "data-fset", [["s=", T("전체", "All")], ["s=found", T("취약점 있음", "With vulnerabilities")], ["s=open", T("확인 못 함", "Not checked")]], `s=${f.s || ""}`),
        search(T("CVE, 패키지와 버전, 이름 검색", "Search CVE, package and version, name"), T("쓰는 서비스 찾기", "Find the services that use it"), st.rq), kinds.length > 1 ? chooser("data-fpick", "kind", T("모든 종류", "Every kind"), kinds.map((k) => [k, k]), f.kind) : "")}</div>`;
      const fits = (s) => !f.kind || svKind(s) === f.kind, q = st.svFind;
      if (q) {
        const names = d.services.filter((s) => fits(s) && svPlace(s, q.find.toLowerCase().split(/\s+/)));
        if (q.wait || q.failed) { st.pane = names.map(svLine); return head + split(tools + (q.wait ? skel : `<div class="rx-list"><div class="rx-empty">${T("찾지 못했습니다. 잠시 후 다시 시도해 주세요.", "The search failed. Try again shortly.")}</div></div>`) + svSection("name", T("이름이 맞는 서비스", "Services with this name"), st.pane)); }
        const hits = (q.services || []).filter(fits), dark_ = (q.unchecked || []).filter((s) => fits(s) && !s.of_platform);
        const own_ = hits.filter((s) => !s.off && !s.of_platform), rest = hits.filter((s) => s.off || s.of_platform);
        const byName = names.filter((s) => !hits.some((h) => h.id === s.id));
        st.pane = hits.map(svHit).concat(byName.map(svLine), dark_.map(svLine));
        const unsure = [dark_.length ? T(`확인 못 한 서비스 ${num(dark_.length)}개`, `${many(dark_.length, "service")} not checked`) : "", q.partly ? T(`일부만 확인한 서비스 ${num(q.partly)}개`, `${many(q.partly, "service")} partly checked`) : "", q.unread_clusters?.length ? T(`안을 읽지 못한 AKS ${num(q.unread_clusters.length)}개`, `${many(q.unread_clusters.length, "AKS cluster")} not read`) : ""].filter(Boolean).join(", ");
        const none = q.services && !own_.length ? `<div class="rx-list"><div class="rx-empty">${T(`읽은 서비스에는 ${esc(q.find)} 항목이 없습니다.`, `${esc(q.find)} was not found in the services that were read.`)}</div></div>` : "";
        return head + split(tools
          + (own_.length ? svSection("hit", q.advisory ? T(`${esc(q.advisory)} 취약점이 있는 서비스`, `Services with ${esc(q.advisory)}`) : T(`${esc(q.find)} 사용 서비스`, `Services that use ${esc(q.find)}`), own_.map(svHit)) : none)
          + (q.cut ? `<p class="rx-rest">${T("결과가 많아 일부만 표시합니다. 버전을 함께 입력하세요.", "There are too many results. Add a version.")}</p>` : "")
          + (unsure ? `<p class="vx-old">${T(`${unsure}에도 있을 수 있습니다.`, `It may also be in: ${unsure}.`)}</p>` : "")
          + svSection("name", T("이름이 맞는 서비스", "Services with this name"), byName.map(svLine))
          + svFold("off-hit", T("꺼져 있거나 Azure가 관리하는 서비스", "Off, or managed by Azure"), rest.map(svHit))
          + (dark_.length ? svFold("dark", T("확인 못 한 서비스", "Services not checked"), dark_.map((s) => ({ ...svLine(s), state: tx(svWhy(s.reasons[0])[0]) }))) : ""));
      }
      const shown = own.filter(fits), found = shown.filter((s) => s.vulnerabilities).sort((a, b) => b.vulnerabilities - a.vulnerabilities), dark_ = shown.filter((s) => s.state === "unchecked"), calm = shown.filter((s) => s.state !== "unchecked" && !s.vulnerabilities);
      const off = d.services.filter((s) => s.off && fits(s)), platform = d.services.filter((s) => s.of_platform && !s.off && fits(s));
      st.pane = d.services.map(svLine);
      const all = !f.s;
      const html = (all || f.s === "open" ? svOpen(dark_, "open") : "") + (all || f.s === "found" ? svSection("found", T("취약점이 있는 서비스", "With vulnerabilities"), found.map(svLine)) : "")
        + (all ? svSection("calm", T("취약점이 나오지 않은 서비스", "No vulnerability found"), calm.map(svLine)) : "")
        + (all ? svFold("platform", T("Azure가 관리하는 서비스", "Managed by Azure"), platform.map(svLine)) + svFold("off", T("꺼져 있는 서비스", "Switched off"), off.map((s) => ({ ...svLine(s), state: s.read || s.state !== "unchecked" ? svLine(s).state : "" }))) : "");
      return head + split(tools + (html || `<div class="rx-list">${d.services.length ? nothing() : `<div class="rx-empty">${T("실행 중인 서비스를 아직 수집하지 않았습니다.", "No running service was collected yet.")}</div>`}</div>`));
    }

    // ---- the panel of one service ----
    const svPack = (k) => {
      const at = [k.fixed ? T(`${esc(k.fixed)}에서 수정`, `Fixed in ${esc(k.fixed)}`) : "", (k.programs || []).map(esc).join(", "), k.found_by === "defender" ? T("Defender가 확인", "Found by Defender") : ""].filter(Boolean).join(" · ");
      return `<li class="vx-gap">${ic("pkg")}<b>${esc(svName(k.name) || T("Defender가 패키지 이름을 알려 주지 않음", "Defender did not name the package"))} ${esc(k.version)}</b><span>${[at, svName(k.name) === (k.name || "") ? "" : `<code>${esc(k.name)}</code>`, ...(k.paths || []).slice(0, 3).map((x) => `<code>${esc(x)}</code>`)].filter(Boolean).join("<br>")}</span></li>`;
    };
    const svImage = (p) => {
      const from = p.source || {}, commit = from.commit ? from.commit.slice(0, 10) : "", web = /^https:\/\/(github\.com|gitlab\.com)\/[\w./-]+$/.test(from.repository || "");
      const source = !from.repository && !commit ? "" : `${T("소스", "Source")}: ${from.repository ? outside(from.repository, esc(from.repository.replace(/^https:\/\//, ""))) : ""} ${commit ? (web ? outside(`${from.repository}/commit/${from.commit}`, `<code>${esc(commit)}</code>`) : `<code>${esc(commit)}</code>`) : ""}`;
      const read_ = p.failure && !p.read_at ? esc(tx(svWhy(p.failure)[1])) : p.read_at ? T(`${ago(Date.parse(p.read_at))} 읽음`, `Read ${ago(Date.parse(p.read_at))}`) : "";
      return `<li class="vx-gap">${ic("pkg")}<b>${esc(p.image ? p.image.split("@")[0] : p.origin === "azure_inventory" ? T("Defender의 프로그램 목록", "Program list of Defender") : T("설치된 프로그램", "Installed programs"))}</b><span>${[p.start_only ? T("시작할 때만 실행", "Runs only at the start") : "", read_].filter(Boolean).join(" · ")}${source ? `<br>${source}` : ""}</span></li>`;
    };
    /** Which instances of a scale set were read. */
    function svInstances(s) {
      const all = s.instances || [], read_ = all.filter((i) => i.read_at).length;
      if (!all.length) return "";
      const line = (i) => `<li class="vx-gap">${ic("pkg")}<b>${T(`인스턴스 ${esc(i.number)}`, `Instance ${esc(i.number)}`)}</b><span>${[i.read_at ? T(`${ago(Date.parse(i.read_at))} 읽음`, `Read ${ago(Date.parse(i.read_at))}`) : i.failure ? "" : T("아직 읽지 않음", "Not read yet"), i.failure ? esc(tx(svWhy(i.failure)[0])) : ""].filter(Boolean).join(" · ")}</span></li>`;
      return `<details data-keep="sv-instances"${all.length < 6 ? " open" : ""}><summary>${T(`실행 중인 인스턴스 ${num(all.length)}대 중 ${num(read_)}대 읽음`, `${num(read_)} of ${many(all.length, "running instance")} read`)}</summary><ul class="rx-res">${all.map(line).join("")}</ul></details>`;
    }
    function serviceBody(o) {
      const known = st.sv?.services.find((s) => s.id === o.raw.id), s = { ...known, ...o.raw, approval: o.raw.approval ?? known?.approval }, q = st.svFind, hit = q?.services?.find((x) => x.id === s.id);
      const packs = [...new Map((hit?.parts || []).flatMap((p) => p.packages).map((k) => [`${k.name} ${k.version}`, k])).values()], cves = [...new Set(packs.flatMap((k) => k.vulnerabilities || []))].filter((c) => c !== q?.advisory);
      const open = s.reasons || [], main = open.find((c) => svAct(c, s.approval)) || open[0], n = known?.vulnerabilities || 0;
      const says = hit ? (q.advisory ? T(`이 서비스에 ${esc(q.advisory)} 취약점이 있습니다.`, `This service has ${esc(q.advisory)}.`) : T("이 서비스가 찾은 패키지를 씁니다.", "This service uses the package.")) + (s.off ? T(" 지금은 꺼져 있습니다.", " It is off now.") : "")
        : s.off ? T("지금은 꺼져 있어 실행되는 프로그램이 없습니다.", "It is off now, so nothing runs in it.") : s.state === "unchecked" ? tx(svWhy(open[0])[1]) : !n && SV_NO_LIST.includes(open[0]) ? tx(svWhy(open[0])[1]) : n ? T(`알려진 취약점 ${num(n)}개가 있는 패키지를 씁니다.`, `It uses packages with ${many(n, "known vulnerability", "known vulnerabilities")}.`) : T("읽은 패키지에서는 알려진 취약점이 나오지 않았습니다.", "No known vulnerability was found in the packages that were read.");
      const fix = [...new Set(packs.filter((k) => k.fixed).map((k) => `${svName(k.name)} ${k.fixed}`))];
      const machine = /vm|virtual-machine/.test(s.type);
      const todo = fix.length ? (machine ? T(`${nameList(fix, 2)} 이상을 설치한 뒤 이것을 쓰는 앱을 다시 시작하세요. 런타임을 함께 담은 앱은 새로 빌드해야 합니다.`, `Install ${nameList(fix, 2)} or later and restart the apps that use it. An app that brings its own runtime has to be built again.`) : T(`${nameList(fix, 2)} 이상으로 올린 뒤 다시 배포하세요.`, `Move to ${nameList(fix, 2)} or later and deploy again.`)) : hit && q.advisory && packs.some((k) => k.name) ? T("고쳐진 버전이 목록에 없습니다. 이 서비스의 인터넷 접근을 먼저 줄이세요.", "The list has no fixed version. Limit the internet access of this service first.") : "";
      return lead(says)
        + placeList(T("대상", "Where"), [{ ...s, group: s.cluster ? `${s.cluster} / ${s.namespace}` : s.group }], 1)
        + part(T("조치 방법", "What to do"), todo)
        + (packs.length ? `<h4>${T(`찾은 패키지 ${num(packs.length)}개`, many(packs.length, "package"))}</h4><ul class="rx-res">${packs.slice(0, 5).map(svPack).join("")}</ul>${packs.length > 5 ? `<details data-keep="sv-packs"><summary>${T(`${num(packs.length - 5)}개 더 보기`, `Show ${num(packs.length - 5)} more`)}</summary><ul class="rx-res">${packs.slice(5).map(svPack).join("")}</ul></details>` : ""}` : "")
        + (cves.length ? `<details data-keep="sv-cves"><summary>${T(`같은 패키지의 다른 취약점 ${num(cves.length)}개`, `${many(cves.length, "other vulnerability", "other vulnerabilities")} of these packages`)}</summary><p class="rx-cves">${cves.map((c) => `<button type="button" class="rx-link" data-using="${esc(c)}">${esc(c)}</button>`).join(" ")}</p></details>` : "")
        + (!s.off && open.length ? `<h4>${s.state === "unchecked" ? T("할 일", "What to do") : T("확인하지 못한 부분", "What is still open")}</h4>${open.map((c) => { const w = svWhy(c); return `<p>${s.state === "unchecked" && open.length === 1 ? "" : `${tx(w[1])} `}${tx(w[2])}</p>`; }).join("")}${main && svAct(main, s.approval) ? `<div class="rx-act is-inline">${svAct(main, s.approval)}</div>` : ""}` : "")
        + (s.off && s.approval && (s.state === "unchecked" || open.includes("old")) ? `<h4>${T("켜기 전에 확인하기", "Check it before it starts")}</h4><p>${T("관리자가 승인하면 VM을 켜지 않고 디스크 사본에서 프로그램 목록을 읽습니다.", "After an administrator's approval the list of programs is read from a copy of its disks. The VM is not started.")}</p><div class="rx-act is-inline">${svLink(svApprove(s.approval), T("승인하고 읽기", "Approve and read"), true, true)}</div>` : "")
        + (!s.off && s.approval && known?.parts?.some((p) => p.read_at && p.origin !== "azure_inventory") && !(main && svAct(main, s.approval).includes("software")) ? `<h4>${T("다시 읽기", "Read it again")}</h4><p>${T("프로그램을 설치하거나 업데이트했다면 다시 읽어야 결과가 바뀝니다. 읽을 때마다 관리자의 승인이 필요합니다.", "After an installation or an update the result changes only with a new reading. Each reading needs an administrator's approval.")}</p><div class="rx-act is-inline">${svLink(svApprove(s.approval), T("승인하고 다시 읽기", "Approve and read again"), false, true)}</div>` : "")
        + (!hit && n ? `<div class="rx-act is-inline"><button type="button" class="rx-btn${open.length ? "" : " is-main"}" data-on-map="${esc(s.name)}">${T("취약점 보기", "Show the vulnerabilities")}</button></div>` : "")
        + ((known?.parts || []).length ? `<h4>${T("확인한 내용", "What was read")}</h4><ul class="rx-res">${known.parts.map(svImage).join("")}</ul>${svInstances(known)}` : "")
        + facts([[T("종류", "Kind"), svKind(s)], [T("읽은 패키지", "Packages read"), known?.packages ? num(known.packages) : ""], [T("목록과 비교", "Compared with the lists"), known?.parts?.[0]?.compared_at ? when(Date.parse(known.parts[0].compared_at)) : ""], [T("이미지 해시", "Image digest"), (known?.parts || []).filter((p) => p.image?.includes("@")).map((p) => `<code>${esc(p.image.split("@")[1].slice(0, 23))}</code>`).join("<br>")]]);
    }
    /** For the detail of a CVE: the services that have it, and how much nobody could look into. */
    function usingPart(use) {
      if (!use) return `<h4>${T("쓰는 서비스", "Services that have it")}</h4>${loading()}`;
      if (use.failed) return `<h4>${T("쓰는 서비스", "Services that have it")}</h4><p>${T("서비스 목록을 읽지 못해 알 수 없습니다.", "Not known, because the list of services could not be read.")}</p>`;
      const hits = use.services.map((s) => ({ ...s, group: s.cluster ? `${s.cluster} / ${s.namespace}` : s.group })), dark_ = use.unchecked.filter((s) => !s.of_platform).length;
      return (hits.length ? placeList(T(`쓰는 서비스 ${num(hits.length)}개`, `${many(hits.length, "service")} with it`), hits, hits.length) : `<h4>${T("쓰는 서비스", "Services that have it")}</h4><p>${T(`확인한 서비스 ${num(use.checked - use.unchecked.length)}개에서는 나오지 않았습니다.`, `Not in the ${many(use.checked - use.unchecked.length, "service")} that could be checked.`)}</p>`)
        + (dark_ ? `<p class="vx-old">${T(`서비스 ${num(dark_)}개는 안을 확인하지 못했습니다. 그 서비스에도 있을 수 있습니다.`, `${many(dark_, "service")} could not be checked. They may have it too.`)}</p>` : "")
        + (hits.length || dark_ ? `<div class="rx-act is-inline"><button type="button" class="rx-btn" data-using="${esc(use.find)}">${T("서비스별로 보기", "Show by service")}</button></div>` : "");
    }
