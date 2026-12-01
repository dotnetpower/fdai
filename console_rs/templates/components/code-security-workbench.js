(function () {
  "use strict";
  const t = (ko, en) => window.fdaiV4I18n?.t ? window.fdaiV4I18n.t(ko, en) : ko;
  function node(tag, className, text) {
    const el = document.createElement(tag);
    if (className) el.className = className;
    if (text != null) el.textContent = text;
    return el;
  }
  function category(rule, weakness, producers) {
    const r = `${rule || ""} ${weakness || ""}`.toLowerCase();
    const p = (Array.isArray(producers) ? producers.join(" ") : String(producers || "")).toLowerCase();
    if (/gitleaks|secret/.test(`${r} ${p}`)) return "secret";
    if (/insecure_configuration|misconfig|\.iac\.|iac-insecure|runs-as-root|suid-sgid|dangerous-exposed-port|missing-healthcheck|world-writable/.test(r) || /trivy config|fdai-rust-iac/.test(p)) return "config";
    if (/vulnerable_dependency|(?:^|\s)(?:cve-|ghsa-|rustsec-|pysec-|go-\d)/.test(r) || /fdai-sca|fdai-image-scanner|trivy/.test(p)) return "dependency";
    return "sast";
  }
  function remediation(cur) {
    const kind = category(cur.ruleId, cur.weaknessClass, cur.producers || cur.tool);
    const rule = `${cur.ruleId || ""} ${cur.weaknessClass || ""} ${(cur.cweIds || []).join(" ")}`.toLowerCase();
    const target = cur.packageName || cur.filePath || cur.path || cur.id;
    if (kind === "dependency") return {
      kind,
      title: t("의존성 업그레이드", "Dependency upgrade"),
      steps: [
        t(`${target}의 공식 권고에서 현재 버전의 영향 범위와 수정 버전을 확인하세요. 수정 버전은 수집되지 않았다면 추정하지 않습니다.`, `Check the official advisory for affected and fixed versions of ${target}. An uncollected fixed version is not inferred.`),
        t("전이 의존성이면 먼저 이를 가져온 상위 패키지를 확인하세요. 호환 가능한 상위 패키지와 매니페스트를 변경하고 패키지 관리자로 lockfile을 다시 생성하세요.", "For a transitive dependency, identify its parent first. Update compatible parent packages and manifests, then regenerate the lockfile with the package manager."),
        t("대상 워크스페이스의 테스트와 동일 스캐너 재검사를 수행하세요. 결과 누락이나 불완전 스캔은 해결 확인이 아닙니다.", "Run the affected workspace tests and the same scanner. Missing results or incomplete coverage do not verify a fix.")
      ],
      command: /cargo|rust/i.test(cur.lang || "") && /^[A-Za-z0-9_-]+$/.test(cur.packageName || "")
        ? `cargo tree --locked -i ${cur.packageName}` : "",
      commandLabel: t("도입 경로 확인 (로컬 조회)", "Inspect dependency path (local read)"),
    };
    if (/elf-no-nx-stack|elf-no-pie/.test(rule)) return {
      kind: "config",
      title: t("ELF 바이너리 메모리 보호(NX · PIE · RELRO) 활성화", "Enable ELF Binary Hardening (NX · PIE · RELRO)"),
      steps: [
        t("컨테이너 내부 ELF 실행 파일에 실행 가능 스택(NX off) 또는 비-PIE 고정 주소가 감지되었습니다.", "Executable stack (NX disabled) or non-PIE fixed executable detected inside container image."),
        t("C/C++/Rust/Go 빌드 링커 플래그에 `-Wl,-z,noexecstack -Wl,-z,relro,-z,now -fPIE -pie`를 적용해 재빌드하세요.", "Rebuild with `-Wl,-z,noexecstack -Wl,-z,relro,-z,now -fPIE -pie` linker hardening flags.")
      ]
    };
    if (/tls-disabled-in-env|cloud-credential-file/.test(rule)) return {
      kind: "secret",
      title: t("컨테이너 환경변수 TLS 무력화 및 자격 증명 파일 제거", "Remove Container TLS Bypass & Credential Files"),
      steps: [
        t("이미지 ENV의 `NODE_TLS_REJECT_UNAUTHORIZED=0`/`PYTHONHTTPSVERIFY=0`/`LD_PRELOAD` 또는 `.aws`/`.kube`/`.azure` 자격 증명 파일을 즉시 제거하세요.", "Remove `NODE_TLS_REJECT_UNAUTHORIZED=0`, `PYTHONHTTPSVERIFY=0`, `LD_PRELOAD`, or baked `.aws`/`.kube`/`.azure` credentials."),
        t("클라우드 접근은 Workload Identity/Managed Identity로 전환하고 사설 CA 인증서는 신뢰 저장소에 마운트하세요.", "Use Workload/Managed Identity and mount private CA bundles cleanly.")
      ]
    };
    if (/nosql-injection|ssti|cors-wildcard-credentials/.test(rule)) return {
      kind: "sast",
      title: t("입력 검증 · 템플릿 샌드박싱 · CORS 출처 제한 적용", "Apply Input Schema Validation, Template Sandboxing & Strict CORS"),
      steps: [
        t("NoSQL 쿼리에는 문자열/원시 객체 대신 명시적 스키마 타입 검증을 적용하고, 템플릿 엔진에 사용자 입력을 직접 컴파일하지 마세요.", "Validate explicit field types for NoSQL queries and never compile untrusted user strings as template source."),
        t("CORS에 `credentials: true`를 쓸 때는 `*` 대신 명시적 허용 출처 목록만 지정하세요.", "When `credentials: true` is enabled, restrict CORS to an explicit origin allowlist instead of `*`.")
      ]
    };
    if (/ghost-secret-in-deleted-layer/.test(rule)) return {
      kind: "secret",
      title: t("삭제 레이어 유령 시크릿 폐기 및 멀티스테이지 재빌드", "Revoke Ghost Secret & Rebuild Without Secret Layer"),
      steps: [
        t("상위 레이어에서 `rm`으로 삭제했더라도 하위 OCI tar 레이어에 평문 시크릿이 영구 잔존합니다. 노출된 키를 즉시 폐기·회전하세요.", "Even if deleted via `rm` in a later layer, the secret remains permanently in the lower OCI layer blob. Revoke and rotate it immediately."),
        t("Dockerfile에서 `COPY .env` / `ARG` 대신 `RUN --mount=type=secret` 또는 멀티스테이지 빌드를 사용해 최종 이미지 레이어에서 완전 제거하세요.", "Replace `COPY .env` / `ARG` with BuildKit `RUN --mount=type=secret` or multi-stage builds so no layer ever holds the secret."),
        t("재빌드 후 `fdai-code-analyzer scan-image`로 `ghost_secrets_count=0`을 재확인하세요.", "Re-verify `ghost_secrets_count=0` with `fdai-code-analyzer scan-image` after rebuild.")
      ]
    };
    if (/sbom-drift-unlisted-package/.test(rule)) return {
      kind: "dependency",
      title: t("첨부 SBOM 드리프트 해소 및 서명 재발행", "Resolve Attached SBOM Drift & Re-Sign"),
      steps: [
        t("이미지에 첨부된 SBOM에 누락된 실제 레이어/정적 ELF 패키지가 발견되었습니다.", "Actual packages extracted from image layers or static ELF binaries are missing from the attached SBOM."),
        t("`fdai-code-analyzer scan-image --sbom-out sbom.cdx.json`으로 전체 레이어·정적 바이너리 포함 CycloneDX 1.5 SBOM을 재생성하세요.", "Regenerate a full CycloneDX 1.5 SBOM covering all layers and static binaries via `fdai-code-analyzer scan-image --sbom-out`."),
        t("Notation 또는 Cosign으로 이미지 다이제스트와 SBOM을 함께 서명·첨부하세요.", "Sign and attach the refreshed SBOM to the image digest using Notation or Cosign.")
      ]
    };
    if (kind === "secret") return {
      kind, title: t("노출 차단과 자격 증명 회전", "Contain exposure and rotate credentials"),
      steps: [
        t("공급자에서 노출된 자격 증명을 폐기하고 새 값으로 회전하세요. 파일에서 값을 지우는 것만으로는 노출이 해소되지 않습니다.", "Revoke and rotate the exposed credential at its provider. Removing it from the file alone does not contain exposure."),
        t("소스와 빌드 출력에서 값을 제거하고 승인된 비밀 저장소 참조로 바꾸세요. Git 이력과 접근 기록의 노출 범위도 검토하세요.", "Remove the value from source and build output, use an approved secret-store reference, and review Git history and access records."),
        t("마스킹 상태를 유지한 채 동일 시크릿 스캐너와 서비스 인증 회귀 테스트로 확인하세요.", "Keep values masked and verify with the same secret scanner and authentication regression tests.")
      ]
    };
    if (/path.traversal|cwe-22/.test(rule)) return {
      kind, title: t("파일 접근 경계 검증", "Validate the file access boundary"),
      steps: [
        t("출처부터 파일 접근 지점까지 흐름을 따라 신뢰할 수 없는 경로 값이 실제로 유입되는지 확인하세요. 탐지 보고만으로 악용 가능성이 입증되지는 않습니다.", "Trace the source to the file access and establish whether an untrusted path is reachable. A scanner report alone does not prove exploitability."),
        t("사용자가 지정한 경로를 허용된 루트 아래로 제한하세요. 정규화 후 경계를 검사하고 심볼릭 링크 우회와 검사·사용 사이의 변경도 차단하세요.", "Confine user paths to the allowed root. Check the boundary after normalization and prevent symlink escapes and check/use races."),
        t("상위 디렉터리 이동, 절대 경로, 인코딩 우회, 심볼릭 링크 입력에 대한 거부 테스트를 추가하고 동일 룰을 재검사하세요.", "Add rejection tests for traversal, absolute paths, encoded escapes, and symlinks, then rescan the same rule.")
      ]
    };
    if (/command.injection|cwe-78|child-process-exec/.test(rule)) return {
      kind, title: t("셸 해석과 인자 경계 분리", "Separate shell interpretation from arguments"),
      steps: [
        t("문자열로 조합한 셸 명령을 제거하고 고정 실행 파일과 분리된 인자 배열을 사용하세요.", "Replace constructed shell commands with a fixed executable and separate argument array."),
        t("허용된 실행 파일·옵션을 검증하고 옵션 주입도 차단하세요. shell=false만으로 모든 위험이 해소되지는 않습니다.", "Validate allowed executables and options, including option injection. shell=false alone is not sufficient."),
        t("메타문자, 공백, 선행 하이픈 입력과 기존 정상 동작을 회귀 테스트하고 재검사하세요.", "Regression-test metacharacters, whitespace, leading hyphens, and valid behavior, then rescan.")
      ]
    };
    if (/sql.injection|sql-format|cwe-89/.test(rule)) return {
      kind, title: t("SQL 데이터 바인딩", "Bind SQL data parameters"),
      steps: [
        t("SQL 데이터 값을 드라이버의 파라미터 바인딩으로 전달하세요. 테이블·열 식별자는 바인딩 대신 허용 목록으로 검증하세요.", "Bind data values using driver parameters. Validate table and column identifiers with allowlists rather than value binding."),
        t("기존 조회 결과와 트랜잭션 동작을 보존하고, 따옴표·주입 입력 회귀 테스트 후 동일 룰을 재검사하세요.", "Preserve query results and transactions, test quoted and injection inputs, and rescan the same rule.")
      ]
    };
    if (/inner.html|unsafe-dom|cwe-79|xss/.test(rule)) return {
      kind, title: t("안전한 DOM 출력", "Use safe DOM output"),
      steps: [
        t("텍스트 출력에는 textContent를 사용하세요. HTML이 꼭 필요하면 검증된 정화기와 URL·속성 허용 목록으로 제한하세요.", "Use textContent for text. If HTML is required, use a reviewed sanitizer and URL/attribute allowlists."),
        t("스크립트·이벤트 속성·위험한 URL 입력 거부와 기존 UI 동작을 테스트하고 재검사하세요.", "Test rejection of scripts, event attributes, and unsafe URLs alongside existing UI behavior, then rescan.")
      ]
    };
    if (kind === "config") return {
      kind, title: t("보고된 설정 규칙 수정", "Fix the reported configuration rule"),
      steps: [
        t("강조된 설정과 원래 룰 설명을 대조해 위반 조건을 확인하세요. 다른 설정 룰의 예제를 그대로 적용하지 마세요.", "Compare the highlighted setting with the reported rule. Do not apply a different configuration rule's example blindly."),
        t("최소 권한과 기존 서비스 요구사항을 함께 검토하고, 변경 계획 또는 dry-run 결과와 롤백 방법을 검토하세요.", "Review least privilege together with service requirements, inspect a plan or dry run, and establish rollback."),
        t("동일 IaC 스캐너와 배포 전 정책 검사로 확인하세요. 콘솔은 설정을 직접 적용하지 않습니다.", "Verify with the same IaC scanner and pre-deployment policies. The Console does not apply the configuration.")
      ]
    };
    return {
      kind, title: t("룰별 수정 검토 필요", "Rule-specific fix review required"),
      steps: [
        t("문제 코드와 탐지 룰을 대조하고 실제 입력·호출 조건을 확인하세요. 이 룰의 자동 패치는 아직 제공되지 않습니다.", "Review the code and rule against real inputs and call conditions. An automatic patch is not available for this rule."),
        t("기존 동작을 보존하는 수정과 해당 룰의 회귀 테스트를 준비하고, 동일 스캐너로 재검사하세요.", "Prepare a behavior-preserving fix with a rule-specific regression test, then rescan with the same scanner.")
      ]
    };
  }
  function inferLanguage(filePath, fallback) {
    const fileName = String(filePath || "").split("/").pop().toLowerCase();
    if (fileName === "cargo.lock" || fileName === "cargo.toml") return "toml";
    if (fileName === "dockerfile" || fileName.startsWith("dockerfile.")) return "bash";
    const extension = fileName.includes(".") ? fileName.split(".").pop() : "";
    return ({
      py: "python", rs: "rust", js: "javascript", jsx: "javascript", mjs: "javascript", cjs: "javascript",
      ts: "typescript", tsx: "typescript", json: "json", toml: "toml",
      yml: "yaml", yaml: "yaml", tf: "terraform", hcl: "terraform",
      sh: "bash", bash: "bash", sql: "sql", go: "rust", rego: "rego", bicep: "bicep",
    })[extension] || fallback || "";
  }

  function highlightLines(rawLines, language) {
    const lines = Array.isArray(rawLines) ? rawLines : [];
    const painted = node("code");
    const source = lines.map((text) => String(text ?? "")).join("\n");
    if (window.fdaiCodeHighlight?.paint) {
      window.fdaiCodeHighlight.paint(painted, source, language);
    } else {
      painted.textContent = source;
    }
    // Highlight the whole window once so tokens spanning multiple lines retain their color.
    const fragments = lines.map(() => document.createDocumentFragment());
    let lineIndex = 0;
    painted.childNodes.forEach((token) => {
      token.textContent.split("\n").forEach((text, index) => {
        if (index) lineIndex += 1;
        if (!text || !fragments[lineIndex]) return;
        const part = token.cloneNode(false);
        part.textContent = text;
        fragments[lineIndex].appendChild(part);
      });
    });
    return fragments;
  }

  function renderInlineProse(target, rawText) {
    const text = String(rawText ?? "");
    const frag = document.createDocumentFragment();
    const re = /`([^`\n]+)`/g;
    let last = 0;
    let m;
    while ((m = re.exec(text)) !== null) {
      if (m.index > last) frag.appendChild(document.createTextNode(text.slice(last, m.index)));
      const chip = node("code", "cs-rv-chip", m[1]);
      frag.appendChild(chip);
      last = m.index + m[0].length;
    }
    if (last < text.length) frag.appendChild(document.createTextNode(text.slice(last)));
    target.replaceChildren(frag);
    return target;
  }

  function formatUnifiedDiff(filePath, hunkHeader, rows) {
    const out = [`--- a/${filePath}`, `+++ b/${filePath}`, hunkHeader];
    rows.forEach((r) => {
      const sign = r.type === "del" ? "-" : r.type === "add" ? "+" : " ";
      out.push(`${sign}${r.text}`);
    });
    return out.join("\n");
  }

  function buildHunk(filePath, contextLines, replaceIdx, replacementTexts, note, badgeText) {
    const startIdx = Math.max(0, replaceIdx - 2);
    const endIdx = Math.min(contextLines.length - 1, replaceIdx + 2);
    const rows = [];
    const oldStart = Number(contextLines[startIdx]?.number || 1);
    let oldCount = 0;
    let newCount = 0;
    let curNew = oldStart;
    for (let i = startIdx; i <= endIdx; i += 1) {
      const ln = contextLines[i];
      const num = Number(ln.number || (oldStart + (i - startIdx)));
      if (i === replaceIdx) {
        rows.push({ type: "del", oldLine: num, newLine: null, text: String(ln.text ?? "") });
        oldCount += 1;
        replacementTexts.forEach((txt) => {
          rows.push({ type: "add", oldLine: null, newLine: curNew, text: txt });
          curNew += 1;
          newCount += 1;
        });
      } else {
        rows.push({ type: "ctx", oldLine: num, newLine: curNew, text: String(ln.text ?? "") });
        oldCount += 1;
        newCount += 1;
        curNew += 1;
      }
    }
    const hunkHeader = `@@ -${oldStart},${oldCount} +${oldStart},${newCount} @@`;
    return {
      filePath,
      hunkHeader,
      rows,
      unifiedDiff: formatUnifiedDiff(filePath, hunkHeader, rows),
      note: note || "",
      badgeText: badgeText || t("권장 초안", "Suggested draft"),
    };
  }

  function buildSuggestedChangeset(cur, ctx) {
    if (!cur) return null;
    const kind = category(cur.ruleId, cur.weaknessClass, cur.producers || cur.tool);
    if (kind === "secret") return null;
    const filePath = String(ctx?.file_path || cur.filePath || cur.path || "").replace(/:[0-9]+$/, "");
    const lines = Array.isArray(ctx?.lines) ? ctx.lines : [];
    const hiStart = Number(ctx?.highlight_start || cur.startLine || 0);
    const rule = `${cur.ruleId || ""} ${cur.weaknessClass || ""} ${(cur.cweIds || []).join(" ")}`.toLowerCase();

    // Sample mode explicit del/add
    if (cur.del && cur.add && !lines.length) {
      const baseLine = hiStart > 0 ? hiStart : 1;
      const rows = [
        { type: "del", oldLine: baseLine, newLine: null, text: String(cur.del) },
        { type: "add", oldLine: null, newLine: baseLine, text: String(cur.add) },
      ];
      const hunkHeader = `@@ -${baseLine},1 +${baseLine},1 @@`;
      return {
        filePath: filePath || "example",
        hunkHeader,
        rows,
        unifiedDiff: formatUnifiedDiff(filePath || "example", hunkHeader, rows),
        note: t("Sample 모드 패치 예시입니다.", "Sample patch illustration."),
        badgeText: t("예시 초안", "Sample draft"),
      };
    }
    if (!lines.length) return null;

    let hitIdx = lines.findIndex((ln) => Number(ln.number) === hiStart);
    if (hitIdx < 0) hitIdx = Math.floor(lines.length / 2);
    const hitLine = String(lines[hitIdx]?.text ?? "");
    const indent = (hitLine.match(/^(\s*)/) || ["", ""])[1];

    // 1. Dependency with measured fixedVersion (never fabricates a version)
    if (kind === "dependency") {
      const fixed = String(cur.fixedVersion || "").trim();
      if (!fixed) return null;
      const installed = String(cur.installedVersion || "").trim();
      const isLockfile = /(?:package-lock\.json|cargo\.lock|uv\.lock|yarn\.lock|pnpm-lock\.yaml)$/i.test(filePath);
      let verIdx = -1;
      for (let offset = 0; offset <= 4; offset += 1) {
        const idx = hitIdx + offset;
        if (idx >= lines.length) break;
        const txt = String(lines[idx]?.text ?? "");
        if ((installed && txt.includes(installed)) || /"version"\s*:\s*"[^"]+"|version\s*=\s*"[^"]+"|==\s*[0-9]/.test(txt)) {
          verIdx = idx;
          break;
        }
      }
      if (verIdx < 0) return null;
      const orig = String(lines[verIdx].text ?? "");
      let updated = orig;
      if (installed && orig.includes(installed)) {
        updated = orig.replace(installed, fixed);
      } else if (/"version"\s*:\s*"[^"]+"/.test(orig)) {
        updated = orig.replace(/("version"\s*:\s*")[^"]+(")/, `$1${fixed}$2`);
      } else if (/version\s*=\s*"[^"]+"/.test(orig)) {
        updated = orig.replace(/(version\s*=\s*")[^"]+(")/, `$1${fixed}$2`);
      } else if (/==\s*[^\s,;]+/.test(orig)) {
        updated = orig.replace(/(==\s*)[^\s,;]+/, `$1${fixed}`);
      }
      if (updated === orig) return null;
      const note = isLockfile
        ? t("lockfile은 직접 편집하지 말고 패키지 매니저 명령으로 수정 버전과 무결성 해시를 함께 재생성하세요.", "Do not edit the lockfile by hand. Regenerate the fixed version and integrity hash with your package manager.")
        : t("의존성 매니페스트 수정 후 lockfile 재생성과 회귀 테스트를 실행하세요.", "Regenerate the lockfile and run regression tests after updating the manifest.");
      return buildHunk(filePath, lines, verIdx, [updated], note, t("수정 버전 기반 초안", "Fixed-version draft"));
    }

    // 2. DOM XSS (innerHTML / outerHTML)
    if (/inner.html|outer.html|unsafe-dom|cwe-79|xss/.test(rule)) {
      const m = hitLine.match(/^(\s*)(.+?)\.(innerHTML|outerHTML)\s*=\s*(.+)$/);
      if (m) {
        const [, sp, targetExpr] = m;
        const replacement = [
          `${sp}// HTML 파싱 대신 안전한 DOM 노드(createElement · textContent)로 교체`,
          `${sp}${targetExpr}.replaceChildren(document.createTextNode(String(safeText)));`,
        ];
        return buildHunk(
          filePath, lines, hitIdx, replacement,
          t("정적 HTML 구조가 필요하면 createElement와 textContent로 노드를 조립해 DOM XSS(CWE-79)를 차단하세요.", "Build structured markup with createElement and textContent to prevent DOM XSS (CWE-79)."),
          t("규칙 기반 초안", "Rule-based draft")
        );
      }
    }

    // 3. Path Traversal (CWE-22)
    if (/path.traversal|cwe-22/.test(rule)) {
      const pyOpen = hitLine.match(/^(\s*)([A-Za-z_][\w.]*)\.open\((.*)\)\s*$/);
      if (pyOpen) {
        const [, sp, pathVar, args] = pyOpen;
        const replacement = [
          `${sp}resolved_path = ${pathVar}.resolve(strict=False)`,
          `${sp}if not resolved_path.is_relative_to(allowed_root.resolve()):`,
          `${sp}    raise ValueError("path outside allowed root")`,
          `${sp}resolved_path.open(${args})`,
        ];
        return buildHunk(
          filePath, lines, hitIdx, replacement,
          t("allowed_root를 실제 허용 기준 디렉터리로 바인딩하고 심볼릭 링크 우회 거부 테스트를 추가하세요.", "Bind allowed_root to the actual permitted directory and add traversal/symlink rejection tests."),
          t("규칙 기반 초안", "Rule-based draft")
        );
      }
    }

    // 4. Command Injection (CWE-78 / child-process-exec)
    if (/command.injection|cwe-78|child-process-exec/.test(rule)) {
      if (/shell\s*=\s*True/.test(hitLine)) {
        return buildHunk(
          filePath, lines, hitIdx,
          [hitLine.replace(/shell\s*=\s*True/, "shell=False")],
          t("명령을 문자열 대신 고정 실행 파일과 인자 리스트([cmd, arg1, ...])로 전달하세요.", "Pass a fixed executable and argument list instead of a shell command string."),
          t("규칙 기반 초안", "Rule-based draft")
        );
      }
      if (/\bexec(?:Sync)?\s*\(/.test(hitLine)) {
        return buildHunk(
          filePath, lines, hitIdx,
          [
            `${indent}// 셸 해석을 제거하고 고정 실행 파일과 인자 배열로 분리`,
            hitLine.replace(/\bexec(Sync)?\s*\(/, "execFile$1("),
          ],
          t("execFile / execFileSync 사용 시 첫 번째 인자는 고정 실행 파일, 두 번째 인자는 검증된 배열로 전달하세요.", "Pass a fixed executable and validated argument array to execFile / execFileSync."),
          t("규칙 기반 초안", "Rule-based draft")
        );
      }
    }

    // 5. IaC / Config deterministic toggles
    if (kind === "config") {
      if (/public_network_access_enabled\s*=\s*true/.test(hitLine)) {
        return buildHunk(filePath, lines, hitIdx, [hitLine.replace(/=\s*true/, "= false")],
          t("변경 전 terraform plan으로 Private Endpoint 및 기존 접근 경로 영향을 확인하세요.", "Run terraform plan to confirm private connectivity before applying."));
      }
      if (/allow_blob_public_access\s*=\s*true/.test(hitLine)) {
        return buildHunk(filePath, lines, hitIdx, [hitLine.replace(/=\s*true/, "= false")],
          t("스토리지 공용 익명 접근을 차단하고 Managed Identity 기반 접근을 확인하세요.", "Disable anonymous blob access and verify Managed Identity access."));
      }
      if (/privileged\s*:\s*true/.test(hitLine)) {
        return buildHunk(filePath, lines, hitIdx, [hitLine.replace(/:\s*true/, ": false")],
          t("권한 상승을 비활성화하고 필요한 최소 Linux capability만 명시하세요.", "Disable privileged mode and grant only required Linux capabilities."));
      }
      if (/runAsNonRoot\s*:\s*false/.test(hitLine)) {
        return buildHunk(filePath, lines, hitIdx, [hitLine.replace(/:\s*false/, ": true")],
          t("컨테이너 이미지의 비루트 UID가 파일 권한과 호환되는지 확인하세요.", "Confirm the container image non-root UID matches required file permissions."));
      }
    }

    return null;
  }

  function buildReviewExplanation(cur, ctx) {
    const kind = category(cur.ruleId, cur.weaknessClass, cur.producers || cur.tool);
    const rule = `${cur.ruleId || ""} ${cur.weaknessClass || ""} ${(cur.cweIds || []).join(" ")}`.toLowerCase();
    const file = String(ctx?.file_path || cur.filePath || cur.path || "").replace(/:[0-9]+$/, "");
    const lineNum = Number(ctx?.highlight_start || cur.startLine || 0);
    const locChip = lineNum > 0 ? `\`${file}\` (\`L${lineNum}\`)` : `\`${file}\``;
    const advId = (Array.isArray(cur.advisoryIds) && cur.advisoryIds[0])
      || (/^(?:CVE|GHSA|RUSTSEC)-/i.test(String(cur.ruleId || "")) ? String(cur.ruleId) : "");
    const cweId = Array.isArray(cur.cweIds) && cur.cweIds[0] ? cur.cweIds[0] : "";

    if (kind === "dependency") {
      const pkg = cur.packageName || t("대상 패키지", "target package");
      const inst = cur.installedVersion ? `\`${cur.installedVersion}\`` : "";
      const fix = cur.fixedVersion ? `\`${cur.fixedVersion}\`` : "";
      const advChip = advId ? `\`${advId}\`` : t("알려진 취약점", "a known vulnerability");
      const reachPart = cur.codeReachability === "reachable"
        ? t(" 코드 도달성 분석에서 실제 호출 경로(`reachable`)가 확인되었습니다.", " Reachability analysis confirms an active call path (`reachable`).")
        : cur.codeReachability === "transitive_only"
        ? t(" 전이 의존성(`transitive_only`)으로 포함되어 있어 상위 패키지 업그레이드 검토가 필요합니다.", " Included transitively (`transitive_only`); review the parent dependency.")
        : "";
      if (fix) {
        return t(
          `${locChip}의 \`${pkg}\`${inst ? ` (${inst})` : ""} 패키지에서 ${advChip} 취약점이 탐지되었습니다. 현재 버전을 수정 버전 ${fix} 이상으로 업그레이드하고 lockfile을 패키지 매니저로 재생성하세요.${reachPart}`,
          `${advChip} was reported for \`${pkg}\`${inst ? ` (${inst})` : ""} in ${locChip}. Upgrade to ${fix} or later and regenerate the lockfile with your package manager.${reachPart}`
        );
      }
      return t(
        `${locChip}에 고정된 \`${pkg}\` 패키지에서 ${advChip} 취약점이 탐지되었습니다. 스캐너에 수정 버전이 기록되지 않았으므로 공식 권고에서 안전 버전을 확인한 뒤 매니페스트와 lockfile을 함께 갱신하세요.${reachPart}`,
        `${advChip} was reported for \`${pkg}\` pinned in ${locChip}. No fixed version was recorded by the scanner; verify the patched version in the official advisory and update both manifest and lockfile.${reachPart}`
      );
    }
    if (kind === "secret") {
      return t(
        `${locChip}에서 민감 자격 증명 패턴(\`${cur.ruleId || "secret"}\`)이 감지되었습니다. 원문 값은 보안 경계에 따라 숨겨지며, 파일 제거만으로는 노출이 끝나지 않으므로 즉시 키 폐기·회전 후 비밀 저장소 참조로 전환해야 합니다.`,
        `A potential credential pattern (\`${cur.ruleId || "secret"}\`) was detected at ${locChip}. Source content is withheld; revoke and rotate the credential before migrating to a secret-store reference.`
      );
    }
    if (/inner.html|outer.html|unsafe-dom|cwe-79|xss/.test(rule)) {
      return t(
        `${locChip}에서 비정제 문자열을 DOM HTML로 직접 대입하는 패턴(\`innerHTML\` / \`outerHTML\`, \`${cweId || "CWE-79"}\`)이 탐지되었습니다. 동적 값이 HTML로 파싱되면 스크립트 실행 위험이 생기므로 \`textContent\` 또는 \`createElement\` 기반 DOM 생성으로 교체하세요.`,
        `Direct HTML assignment (\`innerHTML\` / \`outerHTML\`, \`${cweId || "CWE-79"}\`) was detected at ${locChip}. Replace it with \`textContent\` or explicit DOM nodes (\`createElement\`) so untrusted text is never parsed as HTML.`
      );
    }
    if (/path.traversal|cwe-22/.test(rule)) {
      const stepsCount = Array.isArray(cur.flowSteps) ? cur.flowSteps.length : 0;
      const flowNote = stepsCount > 1
        ? t(` 출처부터 탐지 지점까지 \`${stepsCount}단계\` 데이터 흐름이 기록되어 있습니다.`, ` A \`${stepsCount}-step\` data flow from source to sink is recorded.`)
        : "";
      return t(
        `${locChip}에서 외부 입력을 거친 경로가 파일 접근 호출로 전달되는 패턴(\`${cweId || "CWE-22"}\`)이 탐지되었습니다.${flowNote} 경로를 정규화(\`resolve()\`)한 뒤 허용된 기준 디렉터리 하위인지 검증하고 심볼릭 링크 탈출을 차단하세요.`,
        `Untrusted path data reaches a file operation at ${locChip} (\`${cweId || "CWE-22"}\`).${flowNote} Normalize with \`resolve()\`, enforce containment inside the allowed root, and reject symlink escapes.`
      );
    }
    if (/command.injection|cwe-78|child-process-exec/.test(rule)) {
      return t(
        `${locChip}에서 외부 입력이 명령 실행 경계(\`${cweId || "CWE-78"}\`)에 도달하는 패턴이 탐지되었습니다. 문자열 기반 셸 해석(\`shell=True\`, \`exec\`)을 제거하고 고정 실행 파일과 검증된 인자 배열로 분리하세요.`,
        `Untrusted input reaches command execution at ${locChip} (\`${cweId || "CWE-78"}\`). Remove shell interpolation (\`shell=True\`, \`exec\`) and pass a fixed executable with a validated argument array.`
      );
    }
    if (/sql.injection|sql-format|cwe-89/.test(rule)) {
      return t(
        `${locChip}에서 문자열 조합으로 SQL 쿼리를 구성하는 패턴(\`${cweId || "CWE-89"}\`)이 탐지되었습니다. 데이터 값은 반드시 드라이버 파라미터 바인딩으로 분리하고, 식별자는 허용 목록으로 검증하세요.`,
        `String-constructed SQL was detected at ${locChip} (\`${cweId || "CWE-89"}\`). Pass values through parameterized bindings and validate identifiers against an allowlist.`
      );
    }
    if (kind === "config") {
      return t(
        `${locChip}에서 보안 설정 기준 위반(\`${cur.ruleId || "insecure_configuration"}\`)이 탐지되었습니다. 최소 권한 및 네트워크 격리 기준에 맞춰 구성을 수정하고, 배포 전 \`dry-run\` 또는 \`plan\`으로 운영 영향과 롤백 경로를 확인하세요.`,
        `A security configuration violation (\`${cur.ruleId || "insecure_configuration"}\`) was detected at ${locChip}. Harden the configuration for least privilege and verify operational impact with a plan or dry run.`
      );
    }
    return t(
      `${locChip}에서 \`${cur.ruleId || cur.weaknessClass || "security-rule"}\` 규칙 위반이 탐지되었습니다. 아래 코드 컨텍스트와 탐지 흐름을 확인한 뒤 기존 동작을 보존하는 수정과 회귀 테스트를 적용하세요.`,
      `Rule \`${cur.ruleId || cur.weaknessClass || "security-rule"}\` flagged ${locChip}. Inspect the code context and flow, apply a behavior-preserving fix, and verify with regression tests.`
    );
  }

  function diffViewer(changeset, language) {
    const details = node("details", "cs-rv-diff-box");
    details.setAttribute("open", "");
    const summary = node("summary", "cs-rv-diff-file");
    const left = node("span", "cs-rv-diff-file-left");
    left.append(node("span", "cs-rv-diff-caret", "▸"), node("span", "", changeset.filePath));
    summary.append(left, node("span", "cs-wb-pill", changeset.badgeText));
    details.append(summary);

    const scroll = node("div", "cs-rv-diff-scroll");
    const table = node("div", "cs-rv-diff-table ed-hl");
    table.setAttribute("role", "region");
    table.setAttribute("aria-label", t("권장 수정안 Diff", "Suggested changeset diff"));

    const hunk = node("div", "cs-rv-diff-hunk");
    hunk.append(node("span", "cs-rv-diff-hunk-gutter", "..."), node("span", "cs-rv-diff-hunk-text", changeset.hunkHeader));
    table.append(hunk);

    const frags = highlightLines(changeset.rows.map((r) => r.text), language);
    changeset.rows.forEach((r, idx) => {
      const cls = r.type === "del" ? " is-del" : r.type === "add" ? " is-add" : "";
      const row = node("div", `cs-rv-diff-row${cls}`);
      const sign = r.type === "del" ? "-" : r.type === "add" ? "+" : " ";
      const codeEl = node("code");
      codeEl.appendChild(frags[idx]);
      row.append(
        node("span", "cs-rv-diff-ln", r.oldLine != null ? String(r.oldLine) : ""),
        node("span", "cs-rv-diff-ln", r.newLine != null ? String(r.newLine) : ""),
        node("span", "cs-rv-diff-sign", sign),
        codeEl
      );
      table.append(row);
    });
    scroll.append(table);
    details.append(scroll);
    if (changeset.note) {
      details.append(node("p", "cs-rv-diff-note", changeset.note));
    }
    return details;
  }

  function sourceViewer(ctx, options = {}) {
    const section = node("section", "cs-workbench-source");
    section.setAttribute("aria-label", t("소스 코드", "Source code"));
    const shell = node("div", "cs-wb-file-shell");

    const filePath = options.label || ctx.file_path || t("탐지 코드", "Detected code");
    const sourceLabel = ctx.context_source === "git-blob" ? t("커밋 고정 원문", "Commit-pinned source")
      : ctx.context_source === "retained-scan-snapshot" ? t("스캔 시 보존된 원문", "Retained scan source")
      : ctx.context_source === "scanner-flow-expression" ? t("스캐너 보고 식 (파일 원문 아님)", "Scanner expression (not file source)")
      : t("스캐너 제공 컨텍스트", "Scanner context");

    const hiStart = Number(ctx.highlight_start || 0);
    const hiEnd = Number(ctx.highlight_end || hiStart || 0);

    const head = node("div", "cs-wb-file-head");
    const titleWrap = node("div", "cs-wb-file-title");
    titleWrap.append(node("strong", "cs-wb-file-path", filePath));
    if (options.stepBadge) {
      titleWrap.append(node("span", "cs-wb-pill is-focus-loc", options.stepBadge));
    } else if (hiStart > 0) {
      const locTag = hiEnd > hiStart
        ? `${t("탐지 위치", "Detected")} L${hiStart}-L${hiEnd}`
        : `${t("탐지 위치", "Detected")} L${hiStart}`;
      titleWrap.append(node("span", "cs-wb-pill is-focus-loc", locTag));
    }
    if (ctx.commit_sha) titleWrap.append(node("span", "cs-wb-pill", `commit ${ctx.commit_sha.slice(0, 12)}`));
    titleWrap.append(node("span", "cs-wb-pill", sourceLabel));
    if (ctx.redacted) titleWrap.append(node("span", "cs-wb-pill", t("민감 정보 마스킹", "Sensitive values masked")));
    head.append(titleWrap);

    if (options.headerActions && options.headerActions.length) {
      const actWrap = node("div", "cs-wb-file-actions");
      options.headerActions.forEach((btn) => { if (btn) actWrap.append(btn); });
      head.append(actWrap);
    }
    shell.append(head);

    if (ctx.source_integrity === "scanner-anchor-matched") {
      shell.append(node("p", "cs-wb-banner-note",
        t("저장소·커밋 기록과 스캐너가 보존한 코드 위치를 대조했습니다.", "Matched the repository, revision records, and retained scanner location.")));
    }
    if (ctx.unavailable_reason && !ctx.redacted) {
      shell.append(node("p", "cs-wb-banner-note",
        t("해당 커밋의 파일 원문은 보존되지 않았습니다. 스캐너가 기록한 식만 표시합니다.", "The file source is not retained at this revision. Only the scanner-recorded expression is shown.")));
    }

    const lines = Array.isArray(ctx.lines) ? ctx.lines : [];
    const language = inferLanguage(ctx.file_path || options.label, options.language || ctx.language);
    const fragments = highlightLines(lines.map((line) => line.text), language);

    // Keep the entire fetched source window continuous so inspecting line 1 or any flow step
    // is never split or covered by the review comment card.
    const code = node("div", "cs-workbench-code ed-hl");
    code.tabIndex = 0;
    code.setAttribute("role", "region");
    code.setAttribute("aria-label", t("줄 번호가 있는 코드", "Code with line numbers"));
    if (!lines.length) {
      code.append(node("p", "cs-wb-banner-note", ctx.redacted
        ? t("시크릿 원문은 공개하지 않습니다.", "Secret source is withheld.")
        : t("소스 컨텍스트를 아직 수집하지 못했습니다.", "Source context is not available.")));
    } else {
      lines.forEach((line, idx) => {
        const hit = hiStart > 0 && line.number >= hiStart && line.number <= hiEnd;
        const row = node("div", `cs-workbench-line${hit ? " is-highlighted" : ""}`);
        const content = node("code");
        content.appendChild(fragments[idx]);
        row.append(node("span", "cs-workbench-number", String(line.number)), content);
        code.append(row);
      });
    }
    shell.append(code);

    if (options.navigate && (ctx.has_before || ctx.has_after)) {
      const controls = node("div", "cs-workbench-controls");
      [[ctx.has_before, Math.max(1, (ctx.start_line || 1) - 20), t("위 코드 더 보기", "Earlier lines")],
       [ctx.has_after, Math.min(ctx.total_lines || 1, (lines.at(-1)?.number || 1) + 13), t("아래 코드 더 보기", "Later lines")]].forEach(([enabled, line, label]) => {
        if (!enabled) return;
        const button = node("button", "cs-btn cs-btn-sm", label);
        button.type = "button";
        button.addEventListener("click", () => options.navigate(line));
        controls.append(button);
      });
      shell.append(controls);
    }

    if (options.inlineComment) {
      const slot = node("div", "cs-rv-inline-slot");
      slot.append(options.inlineComment);
      shell.append(slot);
    }

    section.append(shell);
    return section;
  }

  function reviewCommentCard(cur, ctx, options = {}) {
    const card = node("details", "cs-rv-card");
    card.setAttribute("open", "");
    card.setAttribute("aria-label", t("코드 보안 검토 코멘트 및 권장 수정안", "Code security review comment and suggested changeset"));

    // Preserve the canonical finding location when the operator browses another flow step.
    const reviewCtx = options.viewingFlowStep ? (cur.codeContext || null) : ctx;
    const hiStart = Number(reviewCtx?.highlight_start || cur.startLine || 0);
    const hiEnd = Number(reviewCtx?.highlight_end || hiStart || 0);
    const lineRangeText = hiStart > 0
      ? (hiEnd > hiStart ? `L${hiStart} - L${hiEnd}` : `L${hiStart}`)
      : t("전체 파일", "file scope");

    // 1. Collapsible thread header bar ("Comment on lines ...")
    const bar = node("summary", "cs-rv-thread-bar");
    const barLeft = node("span");
    barLeft.append(
      node("span", "cs-rv-thread-caret", "▸"),
      document.createTextNode(t("검토 대상 ", "Comment on ")),
      node("strong", "", lineRangeText)
    );
    bar.append(barLeft);
    if (cur.fixGroupId) {
      bar.append(node("span", "cs-wb-pill", cur.fixGroupId));
    }
    card.append(bar);

    const body = node("div", "cs-rv-body");

    // 2. Author + scanner + severity pill row
    const authorRow = node("div", "cs-rv-author-row");
    const authorLeft = node("div", "cs-rv-author-left");
    const avatar = node("img", "cs-rv-avatar");
    avatar.setAttribute("src", "/agent-icons/heimdall.svg");
    avatar.setAttribute("alt", "");
    authorLeft.append(
      avatar,
      node("span", "cs-rv-author-name", "Heimdall"),
      node("span", "cs-rv-bot-tag", t("규칙 기반", "Deterministic"))
    );
    const producerText = Array.isArray(cur.producers) && cur.producers.length ? cur.producers.join(", ") : (cur.tool || "");
    if (producerText) authorLeft.append(node("span", "cs-wb-pill", producerText));
    if (cur.time) authorLeft.append(node("span", "cs-rv-time", cur.time));

    const sevBucket = String(cur.sev || "undetermined").toLowerCase();
    const sevPill = node(
      "span",
      `cs-rv-sev-pill is-${sevBucket}`,
      `${cur.sevLabel || t("검토", "Review")}${cur.prio ? ` · ${cur.prio}` : ""}`
    );
    authorRow.append(authorLeft, sevPill);
    body.append(authorRow);

    // 3. Inline-chip prose explanation
    const prose = node("p", "cs-rv-prose");
    renderInlineProse(prose, buildReviewExplanation(cur, reviewCtx));
    body.append(prose);

    // 4. Suggested changeset (GitHub dual-gutter diff) when deterministically grounded
    const language = inferLanguage(reviewCtx?.file_path || cur.filePath || cur.path, cur.lang);
    const changeset = buildSuggestedChangeset(cur, reviewCtx);
    if (changeset) {
      const csWrap = node("div", "cs-rv-changeset");
      const labelRow = node("div", "cs-rv-changeset-label");
      labelRow.append(
        node("span", "", t("권장 수정안", "Suggested changeset")),
        node("span", "cs-rv-count-badge", "1")
      );
      csWrap.append(labelRow, diffViewer(changeset, language));
      body.append(csWrap);
    }

    // 5. Optional local inspection / upgrade command (or structured dependency action plan when fixedVersion is unmeasured)
    const guidance = remediation(cur);
    let upgradeCmd = guidance.command || "";
    let upgradeLabel = guidance.commandLabel || t("로컬 확인 명령", "Local command");
    const pkgBase = String(cur.packageName || "").split("@")[0].trim();
    const safePkg = Boolean(pkgBase) && /^[A-Za-z0-9@/_.-]+$/.test(pkgBase);
    const filePath = String(ctx?.file_path || cur.filePath || cur.path || "");
    const isLockfile = /(?:package-lock\.json|cargo\.lock|uv\.lock|yarn\.lock|pnpm-lock\.yaml)$/i.test(filePath);
    const isNpm = /npm|node|javascript|typescript/i.test(cur.lang || "") || /package-lock\.json$/i.test(filePath);
    const isCargo = /cargo|rust/i.test(cur.lang || "") || /cargo\.lock$/i.test(filePath);
    const isPip = /pip|python/i.test(cur.lang || "") || /requirements\.txt$|uv\.lock$/i.test(filePath);

    if (guidance.kind === "dependency" && cur.fixedVersion && safePkg && /^[0-9A-Za-z._+-]+$/.test(cur.fixedVersion)) {
      if (isNpm) {
        upgradeCmd = `npm install ${pkgBase}@${cur.fixedVersion}`;
        upgradeLabel = t("수정 버전 업그레이드 명령 (로컬 실행)", "Upgrade command (run locally)");
      } else if (isCargo) {
        upgradeCmd = `cargo update -p ${pkgBase} --precise ${cur.fixedVersion}`;
        upgradeLabel = t("수정 버전 업그레이드 명령 (로컬 실행)", "Upgrade command (run locally)");
      } else if (isPip) {
        upgradeCmd = `uv lock --upgrade-package ${pkgBase}==${cur.fixedVersion}`;
        upgradeLabel = t("수정 버전 업그레이드 명령 (로컬 실행)", "Upgrade command (run locally)");
      }
    } else if (guidance.kind === "dependency" && !changeset && safePkg) {
      if (isNpm) {
        upgradeCmd = `# 1. 도입 경로 확인\nnpm ls ${pkgBase}\n# 2. 공식 권고에서 확인한 안전 버전으로 갱신\nnpm install ${pkgBase}@<안전버전>`;
        upgradeLabel = t("패키지 매니저 갱신 절차 (로컬 실행)", "Package manager upgrade steps (run locally)");
      } else if (isCargo) {
        upgradeCmd = `# 1. 도입 경로 확인\ncargo tree --locked -i ${pkgBase}\n# 2. 공식 권고에서 확인한 안전 버전으로 갱신\ncargo update -p ${pkgBase} --precise <안전버전>`;
        upgradeLabel = t("패키지 매니저 갱신 절차 (로컬 실행)", "Package manager upgrade steps (run locally)");
      } else if (isPip) {
        upgradeCmd = `# 1. 도입 경로 확인\nuv pip tree --package ${pkgBase}\n# 2. 공식 권고에서 확인한 안전 버전으로 갱신\nuv lock --upgrade-package ${pkgBase}==<안전버전>`;
        upgradeLabel = t("패키지 매니저 갱신 절차 (로컬 실행)", "Package manager upgrade steps (run locally)");
      }
    }

    if (guidance.kind === "dependency" && !changeset) {
      const plan = node("div", "cs-rv-action-plan");
      const planHead = node("div", "cs-rv-action-plan-head");
      planHead.append(node("span", "cs-rv-action-plan-title", t("조치 방법 (패키지 매니저로 버전 갱신)", "How to fix (upgrade via package manager)")));
      if (isLockfile) {
        planHead.append(node("span", "cs-rv-lock-warn", t("lockfile 직접 삭제·편집 금지", "Do not delete or edit lockfile directly")));
      }
      plan.append(planHead);
      if (Array.isArray(options.advisoryLinks) && options.advisoryLinks.length) {
        const linkRow = node("div", "cs-rv-action-links");
        options.advisoryLinks.forEach((lk) => {
          const a = node("a", "cs-advisory-link", `${lk.label} (${t("수정 버전 확인", "check fixed version")})`);
          a.setAttribute("href", lk.href);
          a.setAttribute("target", "_blank");
          a.setAttribute("rel", "noopener noreferrer");
          linkRow.append(a);
        });
        plan.append(linkRow);
      }
      if (upgradeCmd && typeof options.renderCommandBlock === "function") {
        plan.append(options.renderCommandBlock(upgradeCmd, "bash", upgradeLabel));
      } else if (upgradeCmd) {
        plan.append(node("pre", "cs-wb-banner-note", upgradeCmd));
      }
      body.append(plan);
    } else if (upgradeCmd && typeof options.renderCommandBlock === "function") {
      body.append(options.renderCommandBlock(upgradeCmd, "bash", upgradeLabel));
    } else if (upgradeCmd) {
      const cmdPre = node("pre", "cs-wb-banner-note", upgradeCmd);
      body.append(cmdPre);
    }

    // 6. Action buttons row (Copy Diff / Remediation Pack / AI Review)
    const actions = node("div", "cs-rv-actions");
    if (changeset) {
      const copyBtn = node("button", "cs-btn cs-btn-sm", t("Diff 복사", "Copy diff"));
      copyBtn.type = "button";
      copyBtn.addEventListener("click", () => {
        if (options.onCopyDiff) options.onCopyDiff(changeset.unifiedDiff, copyBtn);
      });
      actions.append(copyBtn);
    }
    if (upgradeCmd && typeof options.renderCommandBlock !== "function") {
      const copyCmdBtn = node("button", "cs-btn cs-btn-sm", t("명령 복사", "Copy command"));
      copyCmdBtn.type = "button";
      copyCmdBtn.addEventListener("click", () => {
        if (options.onCopyCommand) options.onCopyCommand(upgradeCmd, copyCmdBtn);
      });
      actions.append(copyCmdBtn);
    }
    if (options.onAskAi) {
      const aiBtn = node("button", "cs-btn cs-btn-sm cs-rv-btn-primary", t("AI 정밀 패치 검토", "Review patch with AI"));
      aiBtn.type = "button";
      aiBtn.addEventListener("click", () => options.onAskAi());
      actions.append(aiBtn);
    }
    if (actions.childNodes.length) body.append(actions);

    // 7. Collapsible verification checklist + extra nodes (flow steps, advisory links, deciding facts)
    const checklist = node("details", "cs-rv-checklist");
    if (!changeset || (Array.isArray(cur.flowSteps) && cur.flowSteps.length > 1)) {
      checklist.setAttribute("open", "");
    }
    const sum = node("summary");
    sum.append(
      node("span", "", `${guidance.title} · ${t("검증 체크리스트", "Verification checklist")}`),
      node("span", "cs-wb-pill", `${guidance.steps.length}${t("단계", " steps")}`)
    );
    checklist.append(sum);
    const clBody = node("div", "cs-rv-checklist-body");
    const stepList = node("ol", "cs-step-list");
    guidance.steps.forEach((s, i) => {
      const li = node("li", "cs-step-item");
      li.append(node("span", "cs-step-num", String(i + 1)), node("span", "", s));
      stepList.append(li);
    });
    clBody.append(stepList);
    if (Array.isArray(options.extraNodes)) {
      options.extraNodes.forEach((extra) => { if (extra) clBody.append(extra); });
    }
    checklist.append(clBody);
    body.append(checklist);

    card.append(body);

    // 8. Honest boundary footer
    const foot = node("div", "cs-rv-foot");
    foot.append(
      node("span", "", changeset
        ? t("규칙 기반 권장 수정안입니다. 콘솔은 저장소를 직접 수정하지 않으며, 적용 전 테스트와 재스캔 검증이 필요합니다.", "Rule-based suggested change. The Console does not modify repositories; test and rescan before closing.")
        : t("수정 가이드입니다. 콘솔은 저장소를 직접 수정하지 않으며, 적용 전 테스트와 재스캔 검증이 필요합니다.", "Fix guidance only. The Console does not modify repositories; test and rescan before closing.")),
      node("span", "cs-wb-pill", t("조회 전용", "Read-only"))
    );
    card.append(foot);

    return card;
  }

  function localizeWeakness(weakness, ruleId) {
    const raw = `${weakness || ""} ${ruleId || ""}`.toLowerCase();
    if (/gitleaks|hardcoded_secret|secret/.test(raw)) return t("시크릿 노출 의심", "Suspected hardcoded secret");
    if (/vulnerable_dependency|(?:^|\s)(?:cve-|ghsa-|rustsec-|go-\d)/.test(raw)) return t("취약한 패키지 의존성", "Vulnerable dependency");
    if (/path.?traversal|cwe-22/.test(raw)) return t("경로 조작 위험", "Path traversal risk");
    if (/command.?injection|child-process-exec|cwe-78/.test(raw)) return t("OS 명령 주입 위험", "OS command injection risk");
    if (/sql.?injection|sql-format|cwe-89/.test(raw)) return t("SQL 삽입 위험", "SQL injection risk");
    if (/cross.?site.?scripting|inner.?html|unsafe-dom|cwe-79|xss/.test(raw)) return t("크로스 사이트 스크립팅(XSS) 위험", "Cross-site scripting (XSS) risk");
    if (/weak-?random|cwe-330/.test(raw)) return t("안전하지 않은 난수 생성", "Insufficiently random values");
    if (/iac-insecure-privilege|insecure_configuration|misconfig|\.iac\./.test(raw)) return t("보안 설정 기준 위반", "Insecure configuration");
    return t("정적 보안 검사 이슈", "Static security finding");
  }

  function localizeFindingTitle(item) {
    if (!item) return "";
    const rawTitle = String(item.rawTitle || item.title || item.humanTitle || "").trim();
    const isEn = Boolean(window.fdaiV4I18n?.isEn?.());
    const filePath = String(item.filePath || item.file_path || item.path || "").replace(/:[0-9]+$/, "");
    const fileBase = filePath ? filePath.split("/").pop() : "";
    const ruleId = String(item.ruleId || item.rule_id || "");
    const weakness = String(item.weaknessClass || item.weakness_class || "");
    const producers = item.producers || item.tool || [];
    const kind = category(ruleId, weakness, producers);
    const cweList = Array.isArray(item.cweIds || item.cwe_ids) ? (item.cweIds || item.cwe_ids) : [];
    const cwe = cweList[0] || (rawTitle.match(/\b(CWE-\d+)\b/i) || [])[1] || "";
    const advList = Array.isArray(item.advisoryIds || item.advisory_ids) ? (item.advisoryIds || item.advisory_ids) : [];
    const adv = advList[0] || (/^(?:CVE|GHSA|RUSTSEC)-/i.test(ruleId) ? ruleId : "") || (rawTitle.match(/\b((?:CVE|GHSA|RUSTSEC)-[A-Z0-9-]+)\b/i) || [])[1] || "";
    const pkg = String(item.packageName || item.package || item.package_name || "").trim();
    const installed = String(item.installedVersion || item.installed_version || "").trim();
    const fixed = String(item.fixedVersion || item.fixed_version || "").trim();
    const reach = String(item.codeReachability || item.code_reachability || "").trim();

    if (isEn) {
      if (rawTitle) return rawTitle.replace(/^\[[^\]]+\]\s*/, "");
      return `${localizeWeakness(weakness, ruleId)}${fileBase ? ` · ${fileBase}` : ""}`;
    }

    // Already readable Korean title (excluding raw scanner brackets or English-only descriptions)
    if (/[가-힣]/.test(rawTitle) && !/^\[fdai-(?:code-analyzer|sca)\]/i.test(rawTitle)) {
      return rawTitle;
    }

    if (kind === "dependency") {
      const pkgTag = pkg ? `${pkg}${installed && !pkg.includes("@") ? `@${installed}` : ""}` : "";
      const fixTag = fixed ? `패치 ${fixed}` : "";
      const reachTag = reach === "reachable" ? "직접 도달" : reach === "transitive_only" ? "전이 의존성" : "";
      const metaPart = [fixTag, reachTag].filter(Boolean).join(" · ");
      const head = [adv, pkgTag].filter(Boolean).join(" · ");
      return `${head ? `${head} ` : ""}취약한 패키지 의존성${metaPart ? ` (${metaPart})` : ""}`;
    }

    if (kind === "secret") {
      const ruleLeaf = ruleId.includes(":") ? ruleId.split(":").pop() : "";
      return `시크릿 노출 의심${fileBase ? ` · ${fileBase}` : ""}${ruleLeaf ? ` (${ruleLeaf})` : ""}`;
    }

    if (kind === "config") {
      if (/0\.0\.0\.0\/0/.test(rawTitle)) {
        return `IaC 공용 개방 설정 (0.0.0.0/0)${fileBase ? ` · ${fileBase}` : ""}`;
      }
      if (/public_network_access_enabled/i.test(rawTitle)) {
        return `IaC 공용 네트워크 허용 설정${fileBase ? ` · ${fileBase}` : ""}`;
      }
      return `${fileBase ? `${fileBase} ` : ""}보안 설정 기준 위반`;
    }

    // SAST findings (fdai-code-analyzer, Semgrep, etc.)
    const sinkMatch = rawTitle.match(/to sink ['"`]([^'"`]+)['"`]/i);
    const stepsMatch = rawTitle.match(/flows in (\d+) steps/i);
    const label = localizeWeakness(weakness, ruleId);
    const cwePart = cwe ? ` (${cwe})` : "";
    const detailPart = sinkMatch
      ? ` · ${sinkMatch[1]}${stepsMatch ? ` (${stepsMatch[1]}단계 흐름)` : ""}`
      : (fileBase ? ` · ${fileBase}` : "");
    return `${label}${cwePart}${detailPart}`;
  }

  function parseFlowStepMessage(rawMsg, kind) {
    const text = String(rawMsg || "").trim();
    const m = text.match(/^\[([^\]]+)\]\s*(.*)$/);
    const tagRaw = (m ? m[1] : "").toLowerCase();
    const expr = (m ? m[2] : text).trim();
    let opLabel = "";
    if (tagRaw.includes("lockfile")) opLabel = t("의존성 고정", "Lockfile pin");
    else if (tagRaw.includes("import") || /^\s*import\b/.test(expr)) opLabel = t("패키지 참조", "Package import");
    else if (tagRaw.includes("return_to_call")) opLabel = t("반환값 전달", "Return to call");
    else if (tagRaw.includes("arg_to_param")) opLabel = t("매개변수 전달", "Arg to param");
    else if (tagRaw.includes("def_use")) opLabel = kind === "sink" ? t("위험 호출", "Sink call") : t("값 전달", "Data flow");
    else if (tagRaw.startsWith("source")) opLabel = t("외부 입력", "Input source");
    else if (tagRaw.startsWith("sink")) opLabel = t("위험 호출", "Sink call");
    return { opLabel, expr };
  }

  function classifyUsageScope(filePath) {
    const p = String(filePath || "").toLowerCase();
    if (/(?:^|\/)(?:vite|vitest|webpack|rollup|jest|babel|eslint|prettier|tailwind|postcss|playwright)\.config\.|(?:^|\/)(?:tests?|__tests__|mocks?|fixtures?|benchmarks_rs|scripts|\.github|\.improve)\/|\.(?:test|spec)\.[a-z]+$|hmr-guard/i.test(p)) {
      return { kind: "dev_config", label: t("개발·빌드 설정", "Dev / build config") };
    }
    return { kind: "runtime", label: t("런타임 코드", "Runtime code") };
  }

  function isLockfilePath(filePath) {
    return /(?:package-lock\.json|cargo\.lock|uv\.lock|yarn\.lock|pnpm-lock\.yaml|go\.sum|requirements\.txt)$/i.test(String(filePath || ""));
  }

  function renderStepInlinePanel(panel, opts) {
    const { fs, stepIdx, cleanPath, fileBase, loadStepSource, language, initialCtx } = opts;
    let loadedCtx = initialCtx || null;
    let reqSeq = 0;

    const renderCode = (ctx) => {
      const lines = Array.isArray(ctx?.lines) ? ctx.lines : [];
      const srcTag = ctx?.context_source === "git-blob" ? t("커밋 고정 원문", "Commit-pinned")
        : ctx?.context_source === "retained-scan-snapshot" ? t("보존된 스캔 원문", "Retained snapshot")
        : ctx?.context_source === "scanner-flow-expression" ? t("스캐너 보고 식", "Scanner expression")
        : t("코드 컨텍스트", "Code context");
      const bar = node("div", "cs-ft-panel-bar");
      const barLeft = node("div", "cs-ft-meta");
      barLeft.append(
        node("span", "cs-ft-panel-path", ctx?.file_path || cleanPath),
        node("span", "cs-wb-pill", srcTag)
      );
      const nav = node("div", "cs-ft-panel-nav");
      if (loadStepSource && ctx?.has_before) {
        const prevBtn = node("button", "cs-ft-nav-btn", t("▲ 위 더 보기", "▲ Earlier"));
        prevBtn.type = "button";
        prevBtn.addEventListener("click", () => fetchAndRender(Math.max(1, (ctx.start_line || 1) - 10)));
        nav.append(prevBtn);
      }
      if (loadStepSource && ctx?.has_after) {
        const nextBtn = node("button", "cs-ft-nav-btn", t("▼ 아래 더 보기", "▼ Later"));
        nextBtn.type = "button";
        nextBtn.addEventListener("click", () => fetchAndRender(Math.min(ctx.total_lines || 1, (lines.at(-1)?.number || 1) + 7)));
        nav.append(nextBtn);
      }
      bar.append(barLeft, nav);

      const codeBox = node("div", "cs-ft-code ed-hl");
      codeBox.setAttribute("role", "region");
      codeBox.setAttribute("aria-label", `${fileBase} ${t("주변 코드", "context source")}`);
      const hiStart = Number(ctx?.highlight_start || fs.line || 0);
      const hiEnd = Number(ctx?.highlight_end || hiStart || 0);
      const lang = inferLanguage(ctx?.file_path || cleanPath, language);
      const frags = highlightLines(lines.map((l) => l.text), lang);
      lines.forEach((ln, i) => {
        const hit = hiStart > 0 && ln.number >= hiStart && ln.number <= hiEnd;
        const row = node("div", `cs-workbench-line${hit ? " is-highlighted" : ""}`);
        const codeEl = node("code");
        codeEl.appendChild(frags[i]);
        row.append(node("span", "cs-workbench-number", String(ln.number)), codeEl);
        codeBox.append(row);
      });
      if (!lines.length) {
        codeBox.append(node("p", "cs-wb-banner-note", ctx?.redacted
          ? t("시크릿 원문은 보안 경계에 따라 숨겨집니다.", "Secret source is withheld.")
          : t("해당 위치의 코드 줄을 불러오지 못했습니다.", "No source lines available for this location.")));
      }
      panel.replaceChildren(bar, codeBox);
    };

    const fetchAndRender = async (lineOverride = null) => {
      if (!loadStepSource) {
        if (loadedCtx) renderCode(loadedCtx);
        return;
      }
      const seq = ++reqSeq;
      const skel = node("div", "cs-ft-skeleton");
      skel.setAttribute("role", "status");
      skel.setAttribute("aria-busy", "true");
      skel.setAttribute("aria-label", t("코드를 불러오는 중입니다.", "Loading source."));
      ["68%", "92%", "54%"].forEach((w) => {
        const b = node("div", "cs-ft-skel-bar");
        b.setAttribute("style", `width:${w}`);
        skel.append(b);
      });
      panel.replaceChildren(skel);
      try {
        const ctx = await loadStepSource(stepIdx, lineOverride);
        if (seq !== reqSeq) return;
        loadedCtx = ctx;
        renderCode(ctx);
      } catch (err) {
        if (seq !== reqSeq) return;
        const msg = node("div", "cs-ft-panel-msg");
        msg.setAttribute("role", "alert");
        msg.append(node("span", "", `${t("해당 위치 원문을 확인하지 못했습니다.", "Could not load source.")} (${err?.message || "unavailable"})`));
        const retry = node("button", "cs-ft-nav-btn", t("다시 시도", "Retry"));
        retry.type = "button";
        retry.addEventListener("click", () => fetchAndRender(lineOverride));
        msg.append(retry);
        panel.replaceChildren(msg);
      }
    };

    return {
      open: () => {
        if (loadedCtx) renderCode(loadedCtx);
        else fetchAndRender(null);
      },
    };
  }

  function flowTimeline(flowSteps, options = {}) {
    const rawSteps = Array.isArray(flowSteps) ? flowSteps : [];
    const indexed = rawSteps
      .map((fs, origIdx) => ({ fs, origIdx }))
      .filter(({ fs }) => fs && fs.path);
    if (!indexed.length) return null;

    const norm = (p) => (typeof options.normalizePath === "function" ? options.normalizePath(p) : String(p || ""));
    const primaryFile = norm(options.primaryFile || "");
    const primaryLine = Number(options.primaryLine || 0);
    const interactive = Boolean(options.interactive);
    const loadStepSource = typeof options.loadStepSource === "function" ? options.loadStepSource : null;
    const preloaded = options.preloadedSteps && typeof options.preloadedSteps === "object" ? options.preloadedSteps : null;

    // 1. Suppress trivial self-referencing lockfile-only flows (e.g. lockfile -> lockfile:2664 with no expressions)
    const allSameAsPrimary = primaryFile && indexed.every(({ fs }) => norm(fs.path) === primaryFile);
    const hasDistinctExpr = indexed.some(({ fs }) => Boolean(parseFlowStepMessage(fs.message, fs.kind).expr));
    if (allSameAsPrimary && !hasDistinctExpr) {
      return null;
    }

    // 2. SCA / Dependency findings: show a clean "Package Usage / Reachability Call-Sites" list
    // instead of a misleading serial 1->2->3->... pipeline, excluding duplicate lockfile step.
    const isDependency = options.findingKind === "dependency"
      || indexed.some(({ fs }) => String(fs.message || "").toLowerCase().includes("[source:lockfile]"));
    if (isDependency) {
      const callSites = indexed.filter(({ fs }) => {
        const clean = norm(fs.path);
        const samePrimary = primaryFile && clean === primaryFile && (!primaryLine || !fs.line || Number(fs.line) === primaryLine);
        const lockEntry = isLockfilePath(clean) && (fs.kind === "source" || samePrimary);
        return !samePrimary && !lockEntry;
      });
      if (!callSites.length) return null;

      let devCount = 0;
      let runtimeCount = 0;
      const classified = callSites.map((entry) => {
        const cleanPath = norm(entry.fs.path);
        const scope = classifyUsageScope(cleanPath);
        if (scope.kind === "runtime") runtimeCount += 1;
        else devCount += 1;
        return { ...entry, cleanPath, scope };
      });

      const wrap = node("div", "cs-usage-wrap");
      const head = node("div", "cs-usage-head");
      const headLeft = node("div", "cs-ft-head-left");
      headLeft.append(
        node("span", "cs-ft-title", t("패키지 사용처 · 도달성 근거", "Package usage · Reachability evidence")),
        node("span", "cs-wb-pill", `${classified.length}${t("곳", " sites")}`)
      );
      const summary = node("div", "cs-usage-summary");
      if (runtimeCount > 0) summary.append(node("span", "cs-usage-scope is-runtime", `${t("런타임 코드", "Runtime")} ${runtimeCount}`));
      if (devCount > 0) summary.append(node("span", "cs-usage-scope", `${t("개발·빌드 설정", "Dev/build")} ${devCount}`));
      const collapseAllBtn = node("button", "cs-ft-collapse-all", t("모두 접기", "Collapse all"));
      collapseAllBtn.type = "button";
      collapseAllBtn.hidden = true;
      summary.append(collapseAllBtn);
      head.append(headLeft, summary);
      wrap.append(head);

      const openSet = new Set();
      const controllers = [];
      const syncCollapse = () => { collapseAllBtn.hidden = openSet.size === 0; };

      const list = node("ul", "cs-usage-list");
      classified.forEach(({ fs, origIdx, cleanPath, scope }) => {
        const row = node("li", "cs-usage-row");
        const slash = cleanPath.lastIndexOf("/");
        const fileBase = slash >= 0 ? cleanPath.slice(slash + 1) : cleanPath;
        const dirPart = slash >= 0 ? cleanPath.slice(0, slash + 1) : "";
        const { expr } = parseFlowStepMessage(fs.message, fs.kind);
        const panelId = `cs-usage-panel-${origIdx}-${Math.random().toString(36).slice(2, 7)}`;

        const top = node("div", "cs-usage-top");
        const info = node("div", "cs-usage-info");
        const meta = node("div", "cs-ft-meta");
        meta.append(
          node("span", `cs-usage-scope${scope.kind === "runtime" ? " is-runtime" : ""}`, scope.label),
          node("span", "cs-ft-file", fileBase)
        );
        if (fs.line) meta.append(node("span", "cs-ft-line-chip", `L${fs.line}`));
        if (dirPart) meta.append(node("span", "cs-ft-dir", dirPart));
        info.append(meta);
        if (expr) info.append(node("code", "cs-usage-code-line", expr));

        const toggleBtn = node("button", "cs-ft-nav-btn", t("주변 코드", "Context"));
        toggleBtn.type = "button";
        toggleBtn.setAttribute("aria-expanded", "false");
        toggleBtn.setAttribute("aria-controls", panelId);
        if (!interactive && !(preloaded && preloaded[origIdx])) toggleBtn.setAttribute("disabled", "");

        top.append(info, toggleBtn);

        const panel = node("div", "cs-ft-panel");
        panel.setAttribute("id", panelId);
        panel.hidden = true;
        const loader = renderStepInlinePanel(panel, {
          fs, stepIdx: origIdx, cleanPath, fileBase, loadStepSource,
          language: options.language, initialCtx: preloaded ? preloaded[origIdx] : null,
        });

        let isOpen = false;
        const setOpen = (next) => {
          isOpen = Boolean(next);
          row.className = `cs-usage-row${isOpen ? " is-open" : ""}`;
          toggleBtn.setAttribute("aria-expanded", String(isOpen));
          toggleBtn.textContent = isOpen ? t("접기", "Hide") : t("주변 코드", "Context");
          panel.hidden = !isOpen;
          if (isOpen) { openSet.add(origIdx); loader.open(); }
          else openSet.delete(origIdx);
          syncCollapse();
        };
        if (interactive || (preloaded && preloaded[origIdx])) {
          toggleBtn.addEventListener("click", () => setOpen(!isOpen));
        }
        if (Array.isArray(options.initialOpenSteps) && options.initialOpenSteps.includes(origIdx)) {
          setOpen(true);
        }
        controllers.push(setOpen);
        row.append(top, panel);
        list.append(row);
      });

      collapseAllBtn.addEventListener("click", () => controllers.forEach((fn) => fn(false)));
      wrap.append(list);
      return wrap;
    }

    // 3. SAST Data-Flow Trace (true Source -> Propagator -> Sink chain)
    const wrap = node("div", "cs-ft-wrap");
    const head = node("div", "cs-ft-head");
    const headLeft = node("div", "cs-ft-head-left");
    headLeft.append(
      node("span", "cs-ft-title", t("데이터 흐름 추적 (출처 → 탐지 지점)", "Data-flow trace (Source → Sink)")),
      node("span", "cs-wb-pill", `${indexed.length}${t("단계", " steps")}`)
    );
    const collapseAllBtn = node("button", "cs-ft-collapse-all", t("모두 접기", "Collapse all"));
    collapseAllBtn.type = "button";
    collapseAllBtn.hidden = true;
    head.append(headLeft, collapseAllBtn);
    wrap.append(head);

    const openBoxes = new Set();
    const syncCollapseAll = () => { collapseAllBtn.hidden = openBoxes.size === 0; };
    const list = node("ol", "cs-ft-list");
    const stepControllers = [];

    indexed.forEach(({ fs, origIdx }, idx) => {
      const kind = fs.kind === "source" ? "source" : fs.kind === "sink" ? "sink" : "step";
      const isLast = idx === indexed.length - 1;
      const cleanPath = norm(fs.path);
      const isPrimaryLocation = Boolean(primaryFile && cleanPath === primaryFile && primaryLine > 0 && Number(fs.line) === primaryLine);

      const li = node("li", `cs-ft-item is-${kind}${isLast ? " is-last" : ""}`);
      const track = node("div", "cs-ft-track");
      track.setAttribute("aria-hidden", "true");
      track.append(node("span", "cs-ft-node", String(idx + 1)));
      if (!isLast) track.append(node("span", "cs-ft-line"));

      const slash = cleanPath.lastIndexOf("/");
      const fileBase = slash >= 0 ? cleanPath.slice(slash + 1) : cleanPath;
      const dirPart = slash >= 0 ? cleanPath.slice(0, slash + 1) : "";
      const roleLabel = kind === "source" ? t("출처", "Source") : kind === "sink" ? t("탐지 지점", "Sink") : t("전파", "Step");
      const { opLabel, expr } = parseFlowStepMessage(fs.message, kind);

      // Avoid duplicating the exact same code already shown in the main source viewer above.
      if (isPrimaryLocation) {
        const box = node("div", "cs-ft-box is-primary-shown");
        const topRow = node("div", "cs-ft-top");
        const topLeft = node("div", "cs-ft-meta");
        topLeft.append(node("span", `cs-ft-role is-${kind}`, roleLabel));
        if (opLabel) topLeft.append(node("span", "cs-ft-op", opLabel));
        topLeft.append(node("span", "cs-ft-file", fileBase));
        if (fs.line) topLeft.append(node("span", "cs-ft-line-chip", `L${fs.line}`));
        if (dirPart) topLeft.append(node("span", "cs-ft-dir", dirPart));
        topRow.append(topLeft, node("span", "cs-wb-pill", t("상단 코드에 표시 중", "Shown in source above")));
        box.append(topRow);
        if (expr) box.append(node("code", "cs-ft-expr", expr));
        li.append(track, box);
        list.append(li);
        return;
      }

      const box = node("div", "cs-ft-box");
      const panelId = `cs-ft-panel-${origIdx}-${Math.random().toString(36).slice(2, 7)}`;

      const trigger = node("button", "cs-ft-trigger");
      trigger.type = "button";
      trigger.setAttribute("aria-expanded", "false");
      trigger.setAttribute("aria-controls", panelId);
      if (!interactive && !(preloaded && preloaded[origIdx])) trigger.setAttribute("disabled", "");

      const actionLabel = node("span", "cs-ft-action");
      const actionCaret = node("span", "cs-ft-caret", "▸");
      const actionText = node("span", "", t("주변 코드", "Inspect context"));
      actionLabel.append(actionCaret, actionText);

      const topRow = node("div", "cs-ft-top");
      const topLeft = node("div", "cs-ft-meta");
      topLeft.append(node("span", `cs-ft-role is-${kind}`, roleLabel));
      if (opLabel) topLeft.append(node("span", "cs-ft-op", opLabel));
      topLeft.append(node("span", "cs-ft-file", fileBase));
      if (fs.line) topLeft.append(node("span", "cs-ft-line-chip", `L${fs.line}`));
      if (dirPart) topLeft.append(node("span", "cs-ft-dir", dirPart));
      topRow.append(topLeft, actionLabel);
      trigger.append(topRow);
      if (expr) trigger.append(node("code", "cs-ft-expr", expr));

      const panel = node("div", "cs-ft-panel");
      panel.setAttribute("id", panelId);
      panel.hidden = true;
      const loader = renderStepInlinePanel(panel, {
        fs, stepIdx: origIdx, cleanPath, fileBase, loadStepSource,
        language: options.language, initialCtx: preloaded ? preloaded[origIdx] : null,
      });

      let isOpen = false;
      const setOpen = (next) => {
        isOpen = Boolean(next);
        box.className = `cs-ft-box${isOpen ? " is-open" : ""}`;
        trigger.setAttribute("aria-expanded", String(isOpen));
        actionText.textContent = isOpen ? t("접기", "Collapse") : t("주변 코드", "Inspect context");
        panel.hidden = !isOpen;
        if (isOpen) { openBoxes.add(origIdx); loader.open(); }
        else openBoxes.delete(origIdx);
        syncCollapseAll();
      };

      if (interactive || (preloaded && preloaded[origIdx])) {
        trigger.addEventListener("click", () => setOpen(!isOpen));
      }
      if (Array.isArray(options.initialOpenSteps) && options.initialOpenSteps.includes(origIdx)) {
        setOpen(true);
      }
      stepControllers.push(setOpen);

      box.append(trigger, panel);
      li.append(track, box);
      list.append(li);
    });

    collapseAllBtn.addEventListener("click", () => stepControllers.forEach((fn) => fn(false)));
    wrap.append(list);
    return wrap;
  }

  /* ==================== SUPPLY CHAIN SBOM · LICENSE · VEX WORKBENCH ==================== */

  function dedupeStrings(arr) {
    if (!Array.isArray(arr)) return [];
    const seen = new Set();
    const out = [];
    for (const raw of arr) {
      const s = String(raw || "").trim();
      if (!s || seen.has(s)) continue;
      seen.add(s);
      out.push(s);
    }
    return out;
  }

  function parseWorkloadEntry(raw) {
    const text = String(raw || "").trim();
    const m = text.match(/^(.*?)\s*\(([^()]+)\)\s*$/);
    const name = m ? m[1].trim() : text;
    const rawKind = m ? m[2].trim().toLowerCase() : "";
    const kindMap = {
      "compute.container-app": [t("컨테이너 앱", "Container App"), "container-app"],
      "compute.container-app-job": [t("컨테이너 앱 작업", "Container App Job"), "container-app"],
      "compute.container-app-environment": [t("컨테이너 앱 환경", "Container App Env"), "container-app"],
      "microsoft.containerinstance/containergroups": [t("컨테이너 인스턴스", "Container Instance"), "container-app"],
      "compute.vm": [t("가상 머신", "Virtual Machine"), "vm"],
      "compute.vm-scale-set": [t("VM 확장 집합", "VM Scale Set"), "vm"],
      "compute.vm-extension": [t("VM 확장", "VM Extension"), "vm"],
      "compute.vm-run-command": [t("VM 실행 명령", "VM Run Command"), "vm"],
      "kubernetes-cluster": [t("AKS 클러스터", "AKS Cluster"), "k8s"],
      "kubernetes-node-pool": [t("AKS 노드 풀", "AKS Node Pool"), "k8s"],
      "container-registry": [t("컨테이너 레지스트리", "Container Registry"), "registry"],
      "compute.web-app": [t("웹 앱", "Web App"), "web"],
      "static-web-app": [t("정적 웹 앱", "Static Web App"), "web"],
      "microsoft.web/certificates": [t("웹 인증서", "Web Certificate"), "web"],
      "api-gateway": [t("API 게이트웨이", "API Gateway"), "network"],
      "network.nat-gateway": [t("NAT 게이트웨이", "NAT Gateway"), "network"],
    };
    const mapped = kindMap[rawKind];
    return {
      raw: text,
      name: name || text,
      rawKind,
      kindLabel: mapped ? mapped[0] : (rawKind || t("워크로드", "Workload")),
      groupKey: mapped ? mapped[1] : "other",
    };
  }

  function workloadGroupLabel(groupKey) {
    const map = {
      "container-app": t("컨테이너 앱", "Container Apps"),
      vm: t("가상 머신 · VMSS", "VMs & VMSS"),
      k8s: t("AKS · 쿠버네티스", "AKS & Kubernetes"),
      registry: t("레지스트리", "Registries"),
      web: t("웹 앱", "Web Apps"),
      network: t("네트워크 · 게이트웨이", "Network & Gateways"),
      other: t("기타 리소스", "Other Resources"),
    };
    return map[groupKey] || map.other;
  }

  function vexStatusMeta(status) {
    const key = String(status || "under_investigation").trim().toLowerCase();
    if (key === "affected") {
      return { key, label: t("영향 있음", "Affected"), tone: "warn", rank: 0 };
    }
    if (key === "fixed") {
      return { key, label: t("수정됨", "Fixed"), tone: "ok", rank: 2 };
    }
    if (key === "not_affected") {
      return { key, label: t("영향 없음", "Not affected"), tone: "neutral", rank: 3 };
    }
    return { key: "under_investigation", label: t("검토 중", "Under review"), tone: "info", rank: 1 };
  }

  function normalizeLicenseLabel(spdx) {
    const raw = String(spdx || "").trim();
    if (!raw || raw.toUpperCase() === "UNKNOWN") {
      return { raw: "UNKNOWN", label: t("미확인", "Unknown"), isUnknown: true };
    }
    return { raw, label: raw, isUnknown: false };
  }

  function formatSbomTimestamp(iso) {
    const s = String(iso || "").trim();
    if (!s) return "-";
    const d = new Date(s);
    if (Number.isNaN(d.getTime())) return s;
    const pad = (n) => String(n).padStart(2, "0");
    return `${d.getFullYear()}-${pad(d.getMonth() + 1)}-${pad(d.getDate())} ${pad(d.getHours())}:${pad(d.getMinutes())}`;
  }

  function normalizeSbomCatalog(rawComponents) {
    const list = Array.isArray(rawComponents) ? rawComponents : [];
    const byName = new Map();
    const items = list.map((c, idx) => {
      const name = String(c.name || "").trim() || "(unknown)";
      const version = String(c.version || "").trim() || "?";
      const ecosystem = String(c.ecosystem || "").trim() || "unknown";
      const repoId = String(c.repo_id || "").trim() || "-";
      const purl = String(c.purl || "").trim() || `pkg:${ecosystem}/${name}@${version}`;
      const vulns = dedupeStrings(c.vulnerability_ids).sort();
      const workloads = dedupeStrings(c.deployed_workloads).map(parseWorkloadEntry);
      const vex = vexStatusMeta(c.vex_status);
      const lic = normalizeLicenseLabel(c.license_spdx);
      const item = {
        key: `${repoId}::${purl}::${idx}`,
        name,
        version,
        ecosystem,
        repoId,
        purl,
        direct: c.direct !== false,
        licenseSpdx: lic.raw,
        licenseLabel: lic.label,
        licenseUnknown: lic.isUnknown,
        licenseForbidden: Boolean(c.license_forbidden),
        vexStatus: vex.key,
        vexLabel: vex.label,
        vexTone: vex.tone,
        vexRank: vex.rank,
        vulnerabilityIds: vulns,
        workloads,
        observedAt: String(c.observed_at || "").trim(),
        runId: String(c.run_id || "").trim(),
        raw: c,
        siblingVersions: [],
        multiVersion: false,
      };
      const groupKey = `${ecosystem}::${name.toLowerCase()}`;
      if (!byName.has(groupKey)) byName.set(groupKey, []);
      byName.get(groupKey).push(item);
      return item;
    });

    let multiVersionPackages = 0;
    byName.forEach((group) => {
      const uniqueVersions = Array.from(new Set(group.map((x) => x.version)));
      if (uniqueVersions.length > 1) {
        multiVersionPackages += 1;
        group.forEach((item) => {
          item.multiVersion = true;
          item.siblingVersions = group.map((peer) => ({
            key: peer.key,
            version: peer.version,
            repoId: peer.repoId,
            vexStatus: peer.vexStatus,
            vulnCount: peer.vulnerabilityIds.length,
          }));
        });
      }
    });

    return { items, multiVersionPackages };
  }

  function buildCycloneDxPayload(items) {
    return {
      bomFormat: "CycloneDX",
      specVersion: "1.5",
      version: 1,
      metadata: {
        timestamp: new Date().toISOString(),
        tools: [{ vendor: "FDAI", name: "fdai-code-analyzer/analyzer-sca" }],
      },
      components: (items || []).map((c) => ({
        type: "library",
        "bom-ref": c.purl || `${c.name}@${c.version || ""}`,
        name: c.name || "",
        version: c.version || "",
        purl: c.purl || "",
        licenses: c.licenseSpdx && c.licenseSpdx !== "UNKNOWN" ? [{ license: { id: c.licenseSpdx } }] : [],
        properties: [
          { name: "fdai:repo", value: String(c.repoId || "") },
          { name: "fdai:ecosystem", value: String(c.ecosystem || "") },
          { name: "fdai:vex_status", value: String(c.vexStatus || "not_affected") },
          { name: "fdai:license_forbidden", value: String(Boolean(c.licenseForbidden)) },
        ],
      })),
    };
  }

  function supplyChainWorkbench(sbomData, options) {
    const opts = options || {};
    const catalog = normalizeSbomCatalog(sbomData?.components);
    const allItems = catalog.items;
    const totalReported = Number.isFinite(Number(sbomData?.count)) ? Number(sbomData.count) : allItems.length;
    const affectedCount = allItems.filter((x) => x.vexStatus === "affected").length;
    const forbiddenCount = allItems.filter((x) => x.licenseForbidden).length;
    const directCount = allItems.filter((x) => x.direct).length;
    const transitiveCount = allItems.length - directCount;
    const pageSize = Math.max(1, Number(opts.pageSize) || 25);

    const state = {
      query: String(opts.query || ""),
      statusFilter: String(opts.initialStatus || "all"), // all | affected | forbidden | multi
      depFilter: "all", // all | direct | transitive
      ecosystem: "all",
      license: "all",
      sort: "risk", // risk | name | cve | workloads
      page: 1,
      selectedKey: opts.initialSelectedKey || null,
      drawerWorkloadGroup: "all",
      drawerWorkloadQuery: "",
      drawerWorkloadExpanded: false,
    };

    const ecosystems = new Map();
    const licenses = new Map();
    allItems.forEach((it) => {
      ecosystems.set(it.ecosystem, (ecosystems.get(it.ecosystem) || 0) + 1);
      licenses.set(it.licenseLabel, (licenses.get(it.licenseLabel) || 0) + 1);
    });

    const root = node("section", "cs-sbom-wb");
    root.setAttribute("aria-label", t("공급망 SBOM (CycloneDX) · 라이선스 · VEX 역추적", "Supply Chain SBOM (CycloneDX) · License · VEX Blast-Radius"));

    // 1. Header with subtle right-aligned export button
    const head = node("div", "cs-sbom-head");
    const headText = node("div", "cs-sbom-head-text");
    headText.append(
      node("h3", "cs-sbom-title", t("공급망 SBOM (CycloneDX) · 라이선스 · VEX 역추적", "Supply Chain SBOM (CycloneDX) · License · VEX Blast-Radius")),
      node("p", "cs-sbom-sub", t("패키지의 취약점 영향(VEX), 라이선스 준수 상태, 배포된 Azure 워크로드를 한눈에 선별하고 행을 클릭해 상세 역추적을 확인합니다.", "Triage open-source VEX impact, license compliance, and deployed Azure workloads, then click any row for full traceback."))
    );

    const headActions = node("div", "cs-sbom-head-actions");
    const exportBtn = node("button", "cs-btn cs-sbom-export-btn", t("CycloneDX 1.5 JSON 내보내기", "Export CycloneDX 1.5 JSON"));
    exportBtn.type = "button";
    headActions.append(exportBtn);
    head.append(headText, headActions);
    root.append(head);

    // 2. Interactive 4-Tile KPI Strip (Calm Slate: 1px neutral border, local semantic dot, zero colored side/top rails)
    const kpiGrid = node("div", "cs-sbom-kpi-grid");
    kpiGrid.setAttribute("role", "group");
    kpiGrid.setAttribute("aria-label", t("공급망 핵심 요약 필터", "Supply chain summary filters"));

    function makeKpiTile(id, label, value, sub, dotTone) {
      const btn = node("button", "cs-sbom-kpi");
      btn.type = "button";
      btn.setAttribute("data-sbom-kpi", id);
      const top = node("div", "cs-sbom-kpi-top");
      top.append(node("span", "cs-sbom-kpi-lbl", label));
      if (dotTone) {
        const dot = node("span", `cs-sbom-dot is-${dotTone}`);
        dot.setAttribute("aria-hidden", "true");
        top.append(dot);
      }
      const val = node("div", "cs-sbom-kpi-val", value);
      const foot = node("div", "cs-sbom-kpi-sub", sub);
      btn.append(top, val, foot);
      btn.addEventListener("click", () => {
        state.statusFilter = (state.statusFilter === id && id !== "all") ? "all" : id;
        state.page = 1;
        renderBody();
      });
      return btn;
    }

    const kpiTiles = {
      all: makeKpiTile(
        "all",
        t("전체 컴포넌트", "Total components"),
        String(totalReported),
        `${t("직접", "Direct")} ${directCount} · ${t("전이", "Transitive")} ${transitiveCount}`,
        ""
      ),
      affected: makeKpiTile(
        "affected",
        t("취약 영향 (VEX)", "VEX affected"),
        String(affectedCount),
        affectedCount > 0 ? t("우선 검토 대상", "Needs priority review") : t("영향 패키지 없음", "No affected packages"),
        affectedCount > 0 ? "warn" : "ok"
      ),
      forbidden: makeKpiTile(
        "forbidden",
        t("금지 라이선스", "Forbidden licenses"),
        String(forbiddenCount),
        forbiddenCount > 0 ? t("정책 위반 확인 필요", "Policy violations found") : t("정책 위반 없음", "All policies satisfied"),
        forbiddenCount > 0 ? "danger" : "ok"
      ),
      multi: makeKpiTile(
        "multi",
        t("다중 버전 패키지", "Multi-version packages"),
        `${catalog.multiVersionPackages}${t("종", "")}`,
        catalog.multiVersionPackages > 0 ? t("버전 통합 검토 대상", "Version fragmentation") : t("단일 버전 일관 유지", "Single version consistent"),
        catalog.multiVersionPackages > 0 ? "info" : "neutral"
      ),
    };
    Object.values(kpiTiles).forEach((btn) => kpiGrid.append(btn));
    root.append(kpiGrid);

    // 3. Search + Facet Filter Toolbar
    const toolbar = node("div", "cs-sbom-toolbar");

    const searchForm = node("form", "cs-sbom-search-form");
    const qInput = node("input", "cs-input cs-sbom-search-input");
    qInput.type = "search";
    qInput.value = state.query;
    qInput.placeholder = t("패키지명, PURL, CVE, 라이선스 역추적 검색...", "Search package, PURL, CVE, or license...");
    qInput.setAttribute("aria-label", t("SBOM 영향 반경 검색", "SBOM blast-radius search"));

    const searchBtn = node("button", "cs-btn cs-btn-accent", t("영향 반경 역추적", "Trace Blast Radius"));
    searchBtn.type = "submit";
    searchForm.append(qInput, searchBtn);
    searchForm.addEventListener("submit", (ev) => {
      ev.preventDefault();
      state.query = qInput.value.trim();
      state.page = 1;
      if (typeof opts.onSearch === "function") {
        opts.onSearch(state.query);
      } else {
        renderBody();
      }
    });

    const filterRow = node("div", "cs-sbom-filter-row");

    // Direct / Transitive segmented toggle
    const depSeg = node("div", "cs-sbom-seg");
    depSeg.setAttribute("role", "group");
    depSeg.setAttribute("aria-label", t("의존성 유형 필터", "Dependency depth filter"));
    const depButtons = [
      ["all", t("전체", "All")],
      ["direct", `${t("직접", "Direct")} ${directCount}`],
      ["transitive", `${t("전이", "Transitive")} ${transitiveCount}`],
    ].map(([val, lbl]) => {
      const b = node("button", "cs-sbom-seg-btn", lbl);
      b.type = "button";
      b.setAttribute("data-sbom-dep", val);
      b.addEventListener("click", () => {
        state.depFilter = val;
        state.page = 1;
        renderBody();
      });
      depSeg.append(b);
      return b;
    });

    // Ecosystem select
    const ecoSelect = node("select", "cs-select cs-sbom-select");
    ecoSelect.setAttribute("aria-label", t("생태계 필터", "Ecosystem filter"));
    const ecoAllOpt = node("option", "", t("생태계: 전체", "Ecosystem: All"));
    ecoAllOpt.value = "all";
    ecoSelect.append(ecoAllOpt);
    Array.from(ecosystems.entries())
      .sort((a, b) => b[1] - a[1] || a[0].localeCompare(b[0]))
      .forEach(([eco, count]) => {
        const opt = node("option", "", `${eco} (${count})`);
        opt.value = eco;
        ecoSelect.append(opt);
      });
    ecoSelect.addEventListener("change", () => {
      state.ecosystem = ecoSelect.value;
      state.page = 1;
      renderBody();
    });

    // License select
    const licSelect = node("select", "cs-select cs-sbom-select");
    licSelect.setAttribute("aria-label", t("라이선스 필터", "License filter"));
    const licAllOpt = node("option", "", t("라이선스: 전체", "License: All"));
    licAllOpt.value = "all";
    licSelect.append(licAllOpt);
    Array.from(licenses.entries())
      .sort((a, b) => b[1] - a[1] || a[0].localeCompare(b[0]))
      .forEach(([lic, count]) => {
        const opt = node("option", "", `${lic} (${count})`);
        opt.value = lic;
        licSelect.append(opt);
      });
    licSelect.addEventListener("change", () => {
      state.license = licSelect.value;
      state.page = 1;
      renderBody();
    });

    // Sort select
    const sortSelect = node("select", "cs-select cs-sbom-select");
    sortSelect.setAttribute("aria-label", t("정렬 기준", "Sort order"));
    [
      ["risk", t("정렬: 위험 우선", "Sort: Risk first")],
      ["cve", t("정렬: CVE 많은 순", "Sort: Most CVEs")],
      ["workloads", t("정렬: 워크로드 많은 순", "Sort: Most workloads")],
      ["name", t("정렬: 이름순", "Sort: Name (A-Z)")],
    ].forEach(([val, lbl]) => {
      const opt = node("option", "", lbl);
      opt.value = val;
      sortSelect.append(opt);
    });
    sortSelect.addEventListener("change", () => {
      state.sort = sortSelect.value;
      state.page = 1;
      renderBody();
    });

    const resetBtn = node("button", "cs-sbom-reset-btn", t("필터 초기화", "Reset filters"));
    resetBtn.type = "button";
    resetBtn.hidden = true;
    resetBtn.addEventListener("click", () => {
      const hadQuery = Boolean(state.query);
      state.query = "";
      qInput.value = "";
      state.statusFilter = "all";
      state.depFilter = "all";
      state.ecosystem = "all";
      ecoSelect.value = "all";
      state.license = "all";
      licSelect.value = "all";
      state.sort = "risk";
      sortSelect.value = "risk";
      state.page = 1;
      if (hadQuery && typeof opts.onSearch === "function") {
        opts.onSearch("");
      } else {
        renderBody();
      }
    });

    const resultMeta = node("span", "cs-sbom-result-meta");

    filterRow.append(depSeg, ecoSelect, licSelect, sortSelect, resetBtn, resultMeta);
    toolbar.append(searchForm, filterRow);
    root.append(toolbar);

    // 4. Table container + Pager
    const tableHost = node("div", "cs-sbom-table-host");
    root.append(tableHost);

    // 5. Master-Detail Right Drawer (embedded in root, modal overlay on open)
    const drawerBackdrop = node("div", "cs-sbom-backdrop");
    drawerBackdrop.hidden = true;
    const drawer = node("aside", "cs-sbom-drawer");
    drawer.setAttribute("role", "dialog");
    drawer.setAttribute("aria-modal", "true");
    drawer.setAttribute("aria-label", t("SBOM 패키지 상세 역추적", "SBOM package traceback details"));
    drawer.hidden = true;
    root.append(drawerBackdrop, drawer);

    let lastFocusedRow = null;

    function getFilteredSorted() {
      const qLow = state.query.trim().toLowerCase();
      let list = allItems.filter((it) => {
        if (state.statusFilter === "affected" && it.vexStatus !== "affected") return false;
        if (state.statusFilter === "forbidden" && !it.licenseForbidden) return false;
        if (state.statusFilter === "multi" && !it.multiVersion) return false;
        if (state.depFilter === "direct" && !it.direct) return false;
        if (state.depFilter === "transitive" && it.direct) return false;
        if (state.ecosystem !== "all" && it.ecosystem !== state.ecosystem) return false;
        if (state.license !== "all" && it.licenseLabel !== state.license) return false;
        if (qLow) {
          const hay = `${it.name} ${it.version} ${it.purl} ${it.repoId} ${it.ecosystem} ${it.licenseSpdx} ${it.licenseLabel} ${it.vulnerabilityIds.join(" ")}`.toLowerCase();
          if (!hay.includes(qLow)) return false;
        }
        return true;
      });

      list = list.slice().sort((a, b) => {
        if (state.sort === "name") {
          return a.name.localeCompare(b.name) || a.version.localeCompare(b.version);
        }
        if (state.sort === "cve") {
          return (b.vulnerabilityIds.length - a.vulnerabilityIds.length)
            || (a.vexRank - b.vexRank)
            || a.name.localeCompare(b.name);
        }
        if (state.sort === "workloads") {
          return (b.workloads.length - a.workloads.length)
            || (a.vexRank - b.vexRank)
            || a.name.localeCompare(b.name);
        }
        // Default: risk-first (Forbidden license -> VEX affected -> CVE count -> Direct -> Name)
        return (Number(b.licenseForbidden) - Number(a.licenseForbidden))
          || (a.vexRank - b.vexRank)
          || (b.vulnerabilityIds.length - a.vulnerabilityIds.length)
          || (Number(b.direct) - Number(a.direct))
          || a.name.localeCompare(b.name)
          || a.version.localeCompare(b.version);
      });
      return list;
    }

    exportBtn.addEventListener("click", () => {
      const targetItems = getFilteredSorted();
      const cdx = buildCycloneDxPayload(targetItems);
      if (typeof opts.onExport === "function") {
        opts.onExport(cdx, targetItems);
        return;
      }
      const blob = new Blob([JSON.stringify(cdx, null, 2)], { type: "application/json" });
      const url = URL.createObjectURL(blob);
      const a = document.createElement("a");
      a.href = url;
      a.download = "fdai-sbom-cyclonedx-1.5.json";
      document.body.appendChild(a);
      a.click();
      a.remove();
      setTimeout(() => URL.revokeObjectURL(url), 1000);
    });

    function closeDrawer() {
      state.selectedKey = null;
      drawer.hidden = true;
      drawerBackdrop.hidden = true;
      tableHost.querySelectorAll("tr.is-selected").forEach((tr) => {
        tr.classList.remove("is-selected");
        tr.setAttribute("aria-selected", "false");
      });
      if (lastFocusedRow && typeof lastFocusedRow.focus === "function" && lastFocusedRow.isConnected) {
        lastFocusedRow.focus();
      }
      lastFocusedRow = null;
    }

    drawerBackdrop.addEventListener("click", closeDrawer);
    const onGlobalKeydown = (ev) => {
      if (!root.isConnected) {
        if (typeof document.removeEventListener === "function") {
          document.removeEventListener("keydown", onGlobalKeydown);
        }
        return;
      }
      if (ev.key === "Escape" && !drawer.hidden) {
        ev.stopPropagation();
        closeDrawer();
      }
    };
    if (typeof document.addEventListener === "function") {
      document.addEventListener("keydown", onGlobalKeydown);
    } else {
      root.addEventListener("keydown", onGlobalKeydown);
    }

    function openDrawerFor(item, triggerEl) {
      if (!item) return;
      state.selectedKey = item.key;
      state.drawerWorkloadGroup = "all";
      state.drawerWorkloadQuery = "";
      state.drawerWorkloadExpanded = false;
      if (triggerEl) lastFocusedRow = triggerEl;
      tableHost.querySelectorAll("tr[data-sbom-key]").forEach((tr) => {
        const active = tr.getAttribute("data-sbom-key") === item.key;
        tr.classList.toggle("is-selected", active);
        tr.setAttribute("aria-selected", String(active));
      });
      renderDrawer(item);
      drawerBackdrop.hidden = false;
      drawer.hidden = false;
      const closeBtn = drawer.querySelector("[data-sbom-drawer-close]");
      if (closeBtn && typeof closeBtn.focus === "function") {
        closeBtn.focus({ preventScroll: true });
      }
    }

    function renderDrawer(item) {
      drawer.textContent = "";

      // Drawer Header
      const dHead = node("div", "cs-sbom-drawer-head");
      const dTitleWrap = node("div", "cs-sbom-drawer-title-wrap");
      const titleLine = node("div", "cs-sbom-drawer-title-line");
      titleLine.append(
        node("h4", "cs-sbom-drawer-title", item.name),
        node("span", "cs-sbom-ver-chip", item.version)
      );
      const badgeLine = node("div", "cs-sbom-drawer-badges");
      const vexPill = node("span", `cs-sbom-status-pill is-${item.vexTone}`);
      const vexDot = node("span", `cs-sbom-dot is-${item.vexTone}`);
      vexDot.setAttribute("aria-hidden", "true");
      vexPill.append(vexDot, document.createTextNode(item.vexLabel));
      badgeLine.append(
        vexPill,
        node("span", "cs-sbom-micro-chip", item.direct ? t("직접 의존성", "Direct") : t("전이 의존성", "Transitive")),
        node("span", "cs-sbom-micro-chip", item.ecosystem)
      );
      if (item.licenseForbidden) {
        badgeLine.append(node("span", "cs-sbom-status-pill is-danger", `${t("금지 라이선스", "Forbidden")}: ${item.licenseLabel}`));
      }
      dTitleWrap.append(titleLine, badgeLine);

      const closeBtn = node("button", "cs-sbom-drawer-close", "×");
      closeBtn.type = "button";
      closeBtn.setAttribute("data-sbom-drawer-close", "1");
      closeBtn.setAttribute("aria-label", t("상세 패널 닫기", "Close details panel"));
      closeBtn.addEventListener("click", closeDrawer);

      dHead.append(dTitleWrap, closeBtn);
      drawer.append(dHead);

      const dBody = node("div", "cs-sbom-drawer-body");

      // Section 1: CycloneDX Identity & PURL
      const idSec = node("section", "cs-sbom-dsec");
      idSec.append(node("div", "cs-sbom-dsec-title", t("패키지 식별 · CycloneDX 메타", "Package Identity · CycloneDX")));

      const purlBox = node("div", "cs-sbom-purl-box");
      purlBox.append(node("code", "cs-sbom-purl-code", item.purl));
      const copyBtn = node("button", "cs-ft-nav-btn", t("PURL 복사", "Copy PURL"));
      copyBtn.type = "button";
      copyBtn.addEventListener("click", () => {
        if (navigator.clipboard && typeof navigator.clipboard.writeText === "function") {
          navigator.clipboard.writeText(item.purl).catch(() => {});
        }
        copyBtn.textContent = t("복사됨", "Copied");
        setTimeout(() => { copyBtn.textContent = t("PURL 복사", "Copy PURL"); }, 1400);
      });
      purlBox.append(copyBtn);
      idSec.append(purlBox);

      const metaGrid = node("dl", "cs-sbom-meta-grid");
      [
        [t("저장소", "Repository"), item.repoId],
        [t("생태계", "Ecosystem"), item.ecosystem],
        [t("라이선스 (SPDX)", "License (SPDX)"), item.licenseForbidden ? `${item.licenseLabel} (${t("정책 위반", "Policy blocked")})` : `${item.licenseLabel}${item.licenseUnknown ? "" : ` (${t("허용", "Allowed")})`}`],
        [t("최근 관측", "Observed"), formatSbomTimestamp(item.observedAt)],
      ].forEach(([k, v]) => {
        const cell = node("div", "cs-sbom-meta-cell");
        cell.append(node("dt", "", k), node("dd", "", v));
        metaGrid.append(cell);
      });
      idSec.append(metaGrid);

      if (item.multiVersion && item.siblingVersions.length > 1) {
        const verBox = node("div", "cs-sbom-siblings");
        verBox.append(node("div", "cs-sbom-siblings-lbl", t(`동일 패키지 다른 설치 버전 (${item.siblingVersions.length}개)`, `Other installed versions (${item.siblingVersions.length})`)));
        const verList = node("div", "cs-sbom-siblings-list");
        item.siblingVersions.forEach((peer) => {
          const isCur = peer.key === item.key;
          const vBtn = node("button", `cs-sbom-sibling-chip${isCur ? " is-current" : ""}`, `${peer.version}${peer.vulnCount > 0 ? ` · CVE ${peer.vulnCount}` : ""}`);
          vBtn.type = "button";
          if (isCur) {
            vBtn.setAttribute("aria-current", "true");
          } else {
            vBtn.addEventListener("click", () => {
              const target = allItems.find((x) => x.key === peer.key);
              if (target) openDrawerFor(target, lastFocusedRow);
            });
          }
          verList.append(vBtn);
        });
        verBox.append(verList);
        idSec.append(verBox);
      }
      dBody.append(idSec);

      // Section 2: Associated Vulnerabilities (deduplicated)
      const vulnSec = node("section", "cs-sbom-dsec");
      const vulnHead = node("div", "cs-sbom-dsec-head");
      vulnHead.append(
        node("div", "cs-sbom-dsec-title", t("연관 취약점 (중복 제거)", "Associated Vulnerabilities")),
        node("span", "cs-sbom-micro-chip", `${item.vulnerabilityIds.length}${t("건", "")}`)
      );
      vulnSec.append(vulnHead);

      if (item.vulnerabilityIds.length > 0) {
        const CVE_PREVIEW_LIMIT = 4;
        let cveExpanded = false;
        const vHost = node("div", "cs-sbom-wl-list-host");
        const renderCves = () => {
          vHost.textContent = "";
          const visible = cveExpanded ? item.vulnerabilityIds : item.vulnerabilityIds.slice(0, CVE_PREVIEW_LIMIT);
          const vList = node("ul", "cs-sbom-cve-list");
          visible.forEach((cveId) => {
            const li = node("li", "cs-sbom-cve-row");
            const left = node("div", "cs-sbom-cve-id");
            const dot = node("span", "cs-sbom-dot is-warn");
            dot.setAttribute("aria-hidden", "true");
            left.append(dot, node("code", "", cveId));
            const act = node("button", "cs-ft-nav-btn", t("취약점 인박스에서 보기", "Open in inbox"));
            act.type = "button";
            act.addEventListener("click", () => {
              if (typeof opts.onInspectCve === "function") {
                closeDrawer();
                opts.onInspectCve(cveId, item);
              }
            });
            li.append(left, act);
            vList.append(li);
          });
          vHost.append(vList);
          if (item.vulnerabilityIds.length > CVE_PREVIEW_LIMIT) {
            const moreBtn = node(
              "button",
              "cs-sbom-wl-more",
              cveExpanded
                ? t(`접기 (상위 ${CVE_PREVIEW_LIMIT}건만 보기)`, `Show fewer (top ${CVE_PREVIEW_LIMIT})`)
                : t(`나머지 ${item.vulnerabilityIds.length - CVE_PREVIEW_LIMIT}건 취약점 모두 보기`, `Show all ${item.vulnerabilityIds.length} CVEs`)
            );
            moreBtn.type = "button";
            moreBtn.addEventListener("click", () => {
              cveExpanded = !cveExpanded;
              renderCves();
            });
            vHost.append(moreBtn);
          }
        };
        renderCves();
        vulnSec.append(vHost);
      } else {
        vulnSec.append(node("p", "cs-sbom-empty-note", t("이 패키지 버전에 보고된 CVE 취약점이 없습니다.", "No CVEs reported for this package version.")));
      }
      dBody.append(vulnSec);

      // Section 3: Deployed Azure Workloads (grouped by resource type + instant search + bounded initial list)
      const wlSec = node("section", "cs-sbom-dsec");
      const wlHead = node("div", "cs-sbom-dsec-head");
      wlHead.append(
        node("div", "cs-sbom-dsec-title", t("배포된 Azure 워크로드 역추적", "Deployed Azure Workloads")),
        node("span", "cs-sbom-micro-chip", `${item.workloads.length}${t("개", "")}`)
      );
      wlSec.append(wlHead);

      if (item.workloads.length === 0) {
        wlSec.append(node("p", "cs-sbom-empty-note", t("현재 실행 중인 Azure 워크로드에 매핑되지 않았습니다 (미배포 또는 코드 전용).", "Not mapped to any running Azure workload (code-only).")));
      } else {
        const groupCounts = new Map();
        item.workloads.forEach((w) => {
          groupCounts.set(w.groupKey, (groupCounts.get(w.groupKey) || 0) + 1);
        });

        const groupBar = node("div", "cs-sbom-wl-groups");
        const wlSearch = node("input", "cs-input cs-sbom-wl-search");
        wlSearch.type = "search";
        wlSearch.placeholder = t("워크로드 이름 또는 리소스 유형 검색...", "Filter workloads by name or type...");
        wlSearch.setAttribute("aria-label", t("배포 워크로드 필터", "Filter deployed workloads"));

        const wlListHost = node("div", "cs-sbom-wl-list-host");

        const renderWorkloads = () => {
          groupBar.textContent = "";
          const mkGroupBtn = (key, label, count) => {
            const b = node("button", `cs-sbom-wl-chip${state.drawerWorkloadGroup === key ? " is-active" : ""}`, `${label} ${count}`);
            b.type = "button";
            b.setAttribute("aria-pressed", String(state.drawerWorkloadGroup === key));
            b.addEventListener("click", () => {
              state.drawerWorkloadGroup = key;
              state.drawerWorkloadExpanded = false;
              renderWorkloads();
            });
            return b;
          };
          groupBar.append(mkGroupBtn("all", t("전체", "All"), item.workloads.length));
          Array.from(groupCounts.entries())
            .sort((a, b) => b[1] - a[1])
            .forEach(([gk, cnt]) => {
              groupBar.append(mkGroupBtn(gk, workloadGroupLabel(gk), cnt));
            });

          const q = state.drawerWorkloadQuery.trim().toLowerCase();
          const matched = item.workloads.filter((w) => {
            if (state.drawerWorkloadGroup !== "all" && w.groupKey !== state.drawerWorkloadGroup) return false;
            if (q && !`${w.name} ${w.kindLabel} ${w.rawKind}`.toLowerCase().includes(q)) return false;
            return true;
          });

          wlListHost.textContent = "";
          if (matched.length === 0) {
            wlListHost.append(node("p", "cs-sbom-empty-note", t("조건에 일치하는 워크로드가 없습니다.", "No workloads match this filter.")));
            return;
          }

          const limit = state.drawerWorkloadExpanded ? matched.length : 12;
          const ul = node("ul", "cs-sbom-wl-list");
          matched.slice(0, limit).forEach((w) => {
            const li = node("li", "cs-sbom-wl-row");
            const nameWrap = node("div", "cs-sbom-wl-name-wrap");
            nameWrap.append(
              node("span", "cs-sbom-wl-name", w.name),
              node("span", "cs-sbom-wl-kind", w.kindLabel)
            );
            const link = node("a", "cs-sbom-wl-link", t("온톨로지", "Ontology"));
            link.href = `/governance/ontology?item=${encodeURIComponent(w.name)}`;
            li.append(nameWrap, link);
            ul.append(li);
          });
          wlListHost.append(ul);

          if (matched.length > 12) {
            const moreBtn = node(
              "button",
              "cs-sbom-wl-more",
              state.drawerWorkloadExpanded
                ? t("접기 (상위 12개만 보기)", "Show fewer (top 12)")
                : t(`나머지 ${matched.length - 12}개 워크로드 모두 보기`, `Show all ${matched.length} workloads`)
            );
            moreBtn.type = "button";
            moreBtn.addEventListener("click", () => {
              state.drawerWorkloadExpanded = !state.drawerWorkloadExpanded;
              renderWorkloads();
            });
            wlListHost.append(moreBtn);
          }
        };

        wlSearch.addEventListener("input", () => {
          state.drawerWorkloadQuery = wlSearch.value;
          state.drawerWorkloadExpanded = false;
          renderWorkloads();
        });

        wlSec.append(groupBar, wlSearch, wlListHost);
        renderWorkloads();
      }
      dBody.append(wlSec);

      drawer.append(dBody);

      // Drawer Footer
      const dFoot = node("div", "cs-sbom-drawer-foot");
      dFoot.append(
        node("span", "", t("CycloneDX 1.5 기준 읽기 전용 역추적 결과입니다.", "Read-only CycloneDX 1.5 traceback view.")),
        node("span", "cs-wb-pill", t("조회 전용", "Read-only"))
      );
      drawer.append(dFoot);
    }

    function renderPager(totalRows, totalPages) {
      if (totalPages <= 1) return null;
      const bar = node("div", "cs-sbom-pager");
      const startIdx = (state.page - 1) * pageSize + 1;
      const endIdx = Math.min(totalRows, state.page * pageSize);
      bar.append(node("span", "cs-sbom-pager-info", t(`${startIdx}-${endIdx} / 총 ${totalRows}건`, `${startIdx}-${endIdx} of ${totalRows}`)));

      const nav = node("div", "cs-sbom-pager-nav");
      const prevBtn = node("button", "cs-sbom-page-btn", t("이전", "Prev"));
      prevBtn.type = "button";
      prevBtn.disabled = state.page <= 1;
      prevBtn.addEventListener("click", () => {
        if (state.page > 1) { state.page -= 1; renderBody(); }
      });
      nav.append(prevBtn);

      const maxButtons = 5;
      let first = Math.max(1, state.page - 2);
      const last = Math.min(totalPages, first + maxButtons - 1);
      first = Math.max(1, last - maxButtons + 1);
      for (let p = first; p <= last; p += 1) {
        const pb = node("button", `cs-sbom-page-btn${p === state.page ? " is-active" : ""}`, String(p));
        pb.type = "button";
        if (p === state.page) pb.setAttribute("aria-current", "page");
        pb.addEventListener("click", () => {
          state.page = p;
          renderBody();
        });
        nav.append(pb);
      }

      const nextBtn = node("button", "cs-sbom-page-btn", t("다음", "Next"));
      nextBtn.type = "button";
      nextBtn.disabled = state.page >= totalPages;
      nextBtn.addEventListener("click", () => {
        if (state.page < totalPages) { state.page += 1; renderBody(); }
      });
      nav.append(nextBtn);
      bar.append(nav);
      return bar;
    }

    function renderBody() {
      // Sync KPI active states
      Object.entries(kpiTiles).forEach(([id, btn]) => {
        const active = state.statusFilter === id;
        btn.classList.toggle("is-active", active);
        btn.setAttribute("aria-pressed", String(active));
      });

      // Sync dependency buttons
      depButtons.forEach((btn) => {
        const active = btn.getAttribute("data-sbom-dep") === state.depFilter;
        btn.classList.toggle("is-active", active);
        btn.setAttribute("aria-pressed", String(active));
      });

      const hasActiveFilter = Boolean(
        state.query
        || state.statusFilter !== "all"
        || state.depFilter !== "all"
        || state.ecosystem !== "all"
        || state.license !== "all"
        || state.sort !== "risk"
      );
      resetBtn.hidden = !hasActiveFilter;

      const filtered = getFilteredSorted();
      const totalPages = Math.max(1, Math.ceil(filtered.length / pageSize));
      if (state.page > totalPages) state.page = totalPages;
      const start = (state.page - 1) * pageSize;
      const pageItems = filtered.slice(start, start + pageSize);

      resultMeta.textContent = filtered.length === allItems.length
        ? t(`전체 ${filtered.length}건`, `${filtered.length} components`)
        : t(`필터 결과 ${filtered.length} / ${allItems.length}건`, `${filtered.length} of ${allItems.length} components`);

      tableHost.textContent = "";

      if (allItems.length === 0) {
        const empty = node("div", "cs-sbom-empty");
        empty.append(
          node("div", "cs-sbom-empty-title", t("수집된 SBOM 컴포넌트가 없습니다", "No SBOM components yet")),
          node("p", "cs-sbom-empty-desc", t("'저장소 · 스캔 이력' 탭에서 저장소 스캔을 실행하면 CycloneDX SBOM과 워크로드 역추적이 자동 적재됩니다.", "Run a scan from the Repositories tab to populate CycloneDX SBOM and workload traceback."))
        );
        tableHost.append(empty);
        return;
      }

      if (filtered.length === 0) {
        const empty = node("div", "cs-sbom-empty");
        empty.append(
          node("div", "cs-sbom-empty-title", t("조건에 일치하는 패키지가 없습니다", "No matching packages")),
          node("p", "cs-sbom-empty-desc", t("검색어나 상태·생태계·라이선스 필터를 완화해 보세요.", "Try relaxing your search query or facet filters."))
        );
        tableHost.append(empty);
        return;
      }

      const wrap = node("div", "cs-sbom-table-wrap");
      const table = node("table", "cs-sbom-table");
      const thead = node("thead", "");
      const headTr = node("tr", "");
      [
        [t("패키지", "Package"), "col-pkg"],
        [t("저장소 · 생태계", "Repo · Ecosystem"), "col-repo"],
        [t("라이선스", "License"), "col-lic"],
        [t("영향 상태 (VEX)", "VEX Status"), "col-vex"],
        [t("취약점 · 배포 범위", "CVEs · Blast Radius"), "col-impact"],
      ].forEach(([lbl, cls]) => {
        const th = node("th", cls, lbl);
        th.scope = "col";
        headTr.append(th);
      });
      thead.append(headTr);
      table.append(thead);

      const tbody = node("tbody", "");
      pageItems.forEach((it) => {
        const tr = node("tr", `cs-sbom-row${state.selectedKey === it.key ? " is-selected" : ""}`);
        tr.setAttribute("data-sbom-key", it.key);
        tr.setAttribute("tabindex", "0");
        tr.setAttribute("aria-selected", String(state.selectedKey === it.key));

        const activate = () => openDrawerFor(it, tr);
        tr.addEventListener("click", activate);
        tr.addEventListener("keydown", (ev) => {
          if (ev.key === "Enter" || ev.key === " ") {
            ev.preventDefault();
            activate();
          }
        });

        // Col 1: Package + Version + Direct/Transitive + Multi-version cue
        const tdPkg = node("td", "col-pkg");
        const pkgLine = node("div", "cs-sbom-pkg-line");
        pkgLine.append(
          node("span", "cs-sbom-pkg-name", it.name),
          node("span", "cs-sbom-ver-chip", it.version)
        );
        const pkgMeta = node("div", "cs-sbom-pkg-meta");
        pkgMeta.append(node("span", "cs-sbom-micro-chip", it.direct ? t("직접", "Direct") : t("전이", "Transitive")));
        if (it.multiVersion) {
          pkgMeta.append(node("span", "cs-sbom-micro-chip is-info", `${it.siblingVersions.length}${t("개 버전", " versions")}`));
        }
        tdPkg.append(pkgLine, pkgMeta);

        // Col 2: Repo · Ecosystem
        const tdRepo = node("td", "col-repo");
        const repoWrap = node("div", "cs-sbom-repo-cell");
        repoWrap.append(
          node("span", "cs-sbom-repo-name", it.repoId),
          node("span", "cs-sbom-micro-chip", it.ecosystem)
        );
        tdRepo.append(repoWrap);

        // Col 3: License
        const tdLic = node("td", "col-lic");
        const licChip = node(
          "span",
          `cs-sbom-lic-chip${it.licenseForbidden ? " is-danger" : it.licenseUnknown ? " is-muted" : ""}`,
          it.licenseLabel
        );
        tdLic.append(licChip);

        // Col 4: VEX Status
        const tdVex = node("td", "col-vex");
        const vexPill = node("span", `cs-sbom-status-pill is-${it.vexTone}`);
        const dot = node("span", `cs-sbom-dot is-${it.vexTone}`);
        dot.setAttribute("aria-hidden", "true");
        vexPill.append(dot, document.createTextNode(it.vexLabel));
        tdVex.append(vexPill);

        // Col 5: Deduplicated CVEs + Compact Workload count + Chevron cue
        const tdImpact = node("td", "col-impact");
        const impactRow = node("div", "cs-sbom-impact-cell");
        const chips = node("div", "cs-sbom-impact-chips");

        if (it.vulnerabilityIds.length > 0) {
          const primaryCve = it.vulnerabilityIds[0];
          const extra = it.vulnerabilityIds.length > 1 ? ` +${it.vulnerabilityIds.length - 1}` : "";
          chips.append(node("span", "cs-sbom-cve-pill", `${primaryCve}${extra}`));
        } else {
          chips.append(node("span", "cs-sbom-quiet-note", t("취약점 없음", "No CVEs")));
        }

        const wlChip = node(
          "span",
          `cs-sbom-wl-count${it.workloads.length > 0 ? "" : " is-none"}`,
          it.workloads.length > 0 ? t(`워크로드 ${it.workloads.length}개`, `${it.workloads.length} workloads`) : t("미배포", "Not deployed")
        );
        chips.append(wlChip);

        const chev = node("span", "cs-sbom-chev", "›");
        chev.setAttribute("aria-hidden", "true");
        impactRow.append(chips, chev);
        tdImpact.append(impactRow);

        tr.append(tdPkg, tdRepo, tdLic, tdVex, tdImpact);
        tbody.append(tr);
      });

      table.append(tbody);
      wrap.append(table);
      tableHost.append(wrap);

      const pager = renderPager(filtered.length, totalPages);
      if (pager) tableHost.append(pager);
    }

    renderBody();
    if (opts.initialSelectedKey) {
      const target = allItems.find((x) => x.key === opts.initialSelectedKey || x.purl === opts.initialSelectedKey);
      if (target) openDrawerFor(target, null);
    }
    return root;
  }

  window.fdaiCodeSecurityUI = {
    category,
    remediation,
    sourceViewer,
    diffViewer,
    reviewCommentCard,
    buildSuggestedChangeset,
    buildReviewExplanation,
    renderInlineProse,
    localizeWeakness,
    localizeFindingTitle,
    flowTimeline,
    normalizeSbomCatalog,
    parseWorkloadEntry,
    buildCycloneDxPayload,
    supplyChainWorkbench,
  };
})();
