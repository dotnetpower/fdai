//! OWASP Top 10 (2021/2025), CWE Top 25 (2024/2025), MITRE CWE 5.0 Compliance Metadata,
//! Auto-Remediation Patch Templates (`SARIF fixes[]`), and Audited Inline Suppression Engine.

use serde::{Deserialize, Serialize};

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct CweComplianceMeta {
    pub cwe_id: &'static str,
    pub cwe_name: &'static str,
    pub owasp_top10: &'static str,
    pub cwe_top25_rank: Option<u8>,
    pub fix_summary: &'static str,
    pub fix_example: &'static str,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct InlineSuppressionDirective {
    pub rule_id: String,
    pub reason: String,
    pub line: u32,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct SuppressedFindingRecord {
    pub finding_id: String,
    pub rule_id: String,
    pub cwe_id: String,
    pub file: String,
    pub line: u32,
    pub reason: String,
    pub kind: String,
}

/// Authoritative Wave-8 MITRE CWE 5.0 + OWASP Top 10 + CWE Top 25 catalog (52+ CWEs).
pub const CWE_COMPLIANCE_CATALOG: &[CweComplianceMeta] = &[
    CweComplianceMeta {
        cwe_id: "CWE-22",
        cwe_name: "Improper Limitation of a Pathname to a Restricted Directory ('Path Traversal')",
        owasp_top10: "A01:2021-Broken Access Control",
        cwe_top25_rank: Some(5),
        fix_summary: "Canonicalize path and verify it starts with the allowed base directory (or use tarfile filter='data').",
        fix_example: "safe = (BASE_DIR / Path(user_name).name).resolve(); assert safe.is_relative_to(BASE_DIR)",
    },
    CweComplianceMeta {
        cwe_id: "CWE-78",
        cwe_name: "Improper Neutralization of Special Elements used in an OS Command ('OS Command Injection')",
        owasp_top10: "A03:2021-Injection",
        cwe_top25_rank: Some(7),
        fix_summary: "Pass arguments as an argv array with shell=False instead of invoking a shell.",
        fix_example: "subprocess.run([\"/usr/bin/tool\", user_arg], shell=False, check=True)",
    },
    CweComplianceMeta {
        cwe_id: "CWE-79",
        cwe_name: "Improper Neutralization of Input During Web Page Generation ('Cross-site Scripting')",
        owasp_top10: "A03:2021-Injection",
        cwe_top25_rank: Some(1),
        fix_summary: "Apply context-aware HTML escaping or use safe DOM text APIs (textContent) instead of raw HTML sinks.",
        fix_example: "el.textContent = userInput; // or html.escape(user_input)",
    },
    CweComplianceMeta {
        cwe_id: "CWE-89",
        cwe_name: "Improper Neutralization of Special Elements used in an SQL Command ('SQL Injection')",
        owasp_top10: "A03:2021-Injection",
        cwe_top25_rank: Some(3),
        fix_summary: "Replace string concatenation with parameterized prepared statements / bind variables.",
        fix_example: "cursor.execute(\"SELECT * FROM users WHERE id = %s\", (user_id,))",
    },
    CweComplianceMeta {
        cwe_id: "CWE-90",
        cwe_name: "Improper Neutralization of Special Elements used in an LDAP Query ('LDAP Injection')",
        owasp_top10: "A03:2021-Injection",
        cwe_top25_rank: None,
        fix_summary: "Escape LDAP filter metacharacters using ldap.filter.escape_filter_chars / RFC 4515 escaping.",
        fix_example: "safe = escape_filter_chars(user_input); conn.search(base, f\"(uid={safe})\")",
    },
    CweComplianceMeta {
        cwe_id: "CWE-94",
        cwe_name: "Improper Control of Generation of Code ('Code Injection')",
        owasp_top10: "A03:2021-Injection",
        cwe_top25_rank: Some(11),
        fix_summary: "Eliminate dynamic eval/exec/Function execution on untrusted data; use an explicit allowlist dispatch table.",
        fix_example: "ALLOWED_OPS.get(op_name, default_op)(validated_arg)",
    },
    CweComplianceMeta {
        cwe_id: "CWE-117",
        cwe_name: "Improper Output Neutralization for Logs ('Log Injection')",
        owasp_top10: "A09:2021-Security Logging and Monitoring Failures",
        cwe_top25_rank: None,
        fix_summary: "Strip CR/LF control characters or emit structured JSON log fields instead of interpolated strings.",
        fix_example: "logger.info(\"login\", extra={\"user\": user.replace(\"\\r\", \"\").replace(\"\\n\", \"\")})",
    },
    CweComplianceMeta {
        cwe_id: "CWE-119",
        cwe_name: "Improper Restriction of Operations within the Bounds of a Memory Buffer",
        owasp_top10: "A06:2021-Vulnerable and Outdated Components",
        cwe_top25_rank: Some(20),
        fix_summary: "Avoid unsafe memory transmutation or unchecked raw pointer arithmetic; use bounds-checked slices.",
        fix_example: "Use safe TryFrom / slice::get instead of std::mem::transmute or raw pointer offsets.",
    },
    CweComplianceMeta {
        cwe_id: "CWE-120",
        cwe_name: "Buffer Copy without Checking Size of Input ('Classic Buffer Overflow')",
        owasp_top10: "A06:2021-Vulnerable and Outdated Components",
        cwe_top25_rank: None,
        fix_summary: "Use bounded copy routines (snprintf/strlcpy) with explicit destination capacity checks.",
        fix_example: "snprintf(dst, sizeof(dst), \"%s\", src);",
    },
    CweComplianceMeta {
        cwe_id: "CWE-134",
        cwe_name: "Use of Externally-Controlled Format String",
        owasp_top10: "A03:2021-Injection",
        cwe_top25_rank: None,
        fix_summary: "Use a constant format string literal and pass user data strictly as format arguments.",
        fix_example: "printf(\"%s\", user_str);",
    },
    CweComplianceMeta {
        cwe_id: "CWE-200",
        cwe_name: "Exposure of Sensitive Information to an Unauthorized Actor",
        owasp_top10: "A01:2021-Broken Access Control",
        cwe_top25_rank: Some(17),
        fix_summary: "Disable GraphQL introspection/playgrounds and diagnostic metadata endpoints in production.",
        fix_example: "new ApolloServer({ introspection: process.env.NODE_ENV !== 'production' })",
    },
    CweComplianceMeta {
        cwe_id: "CWE-208",
        cwe_name: "Observable Timing Discrepancy",
        owasp_top10: "A02:2021-Cryptographic Failures",
        cwe_top25_rank: None,
        fix_summary: "Compare secrets, tokens, and MAC digests with constant-time comparison primitives.",
        fix_example: "hmac.compare_digest(actual_sig, expected_sig) // or crypto.timingSafeEqual(a, b)",
    },
    CweComplianceMeta {
        cwe_id: "CWE-209",
        cwe_name: "Generation of Error Message Containing Sensitive Information",
        owasp_top10: "A05:2021-Security Misconfiguration",
        cwe_top25_rank: None,
        fix_summary: "Disable debug mode in production and return opaque correlation IDs instead of raw stack traces.",
        fix_example: "app.run(debug=False) // log full stack server-side only",
    },
    CweComplianceMeta {
        cwe_id: "CWE-250",
        cwe_name: "Execution with Unnecessary Privileges",
        owasp_top10: "A04:2021-Insecure Design",
        cwe_top25_rank: None,
        fix_summary: "Run containers and workloads as a non-root UID with dropped Linux capabilities and readOnlyRootFilesystem.",
        fix_example: "USER 65532:65532  # securityContext.runAsNonRoot: true",
    },
    CweComplianceMeta {
        cwe_id: "CWE-276",
        cwe_name: "Incorrect Default Permissions",
        owasp_top10: "A05:2021-Security Misconfiguration",
        cwe_top25_rank: None,
        fix_summary: "Remove SUID/SGID bits and world-writable permissions from container binaries and sensitive paths.",
        fix_example: "RUN chmod a-s,o-w /path/to/binary",
    },
    CweComplianceMeta {
        cwe_id: "CWE-287",
        cwe_name: "Improper Authentication",
        owasp_top10: "A07:2021-Identification and Authentication Failures",
        cwe_top25_rank: Some(13),
        fix_summary: "Enforce strong authentication, eliminate duplicate UID 0 / empty-password accounts, and verify credentials.",
        fix_example: "Lock system accounts with `usermod -L` and require signed identity tokens.",
    },
    CweComplianceMeta {
        cwe_id: "CWE-295",
        cwe_name: "Improper Certificate Validation",
        owasp_top10: "A07:2021-Identification and Authentication Failures",
        cwe_top25_rank: None,
        fix_summary: "Enable strict TLS certificate verification and pin corporate/system CA bundles instead of disabling checks.",
        fix_example: "requests.get(url, verify=True, timeout=10)",
    },
    CweComplianceMeta {
        cwe_id: "CWE-306",
        cwe_name: "Missing Authentication for Critical Function",
        owasp_top10: "A07:2021-Identification and Authentication Failures",
        cwe_top25_rank: Some(25),
        fix_summary: "Enforce authentication and role-based authorization middleware before executing privileged handlers.",
        fix_example: "@require_auth(role=\"admin\")",
    },
    CweComplianceMeta {
        cwe_id: "CWE-312",
        cwe_name: "Cleartext Storage of Sensitive Information",
        owasp_top10: "A02:2021-Cryptographic Failures",
        cwe_top25_rank: None,
        fix_summary: "Never bake cloud credentials or private keys into container layers; inject ephemeral workload identities at runtime.",
        fix_example: "Use Managed Identity / OIDC workload identity instead of ~/.aws/credentials or key files.",
    },
    CweComplianceMeta {
        cwe_id: "CWE-327",
        cwe_name: "Use of a Broken or Risky Cryptographic Algorithm",
        owasp_top10: "A02:2021-Cryptographic Failures",
        cwe_top25_rank: None,
        fix_summary: "Upgrade legacy DES/3DES/RC4/ECB ciphers to authenticated encryption (AES-256-GCM or ChaCha20-Poly1305).",
        fix_example: "Cipher.getInstance(\"AES/GCM/NoPadding\")",
    },
    CweComplianceMeta {
        cwe_id: "CWE-328",
        cwe_name: "Use of Weak Hash",
        owasp_top10: "A02:2021-Cryptographic Failures",
        cwe_top25_rank: None,
        fix_summary: "Replace MD5/SHA-1 with SHA-256/SHA-512/BLAKE3 (or Argon2id/scrypt for passwords).",
        fix_example: "hashlib.sha256(data).hexdigest()",
    },
    CweComplianceMeta {
        cwe_id: "CWE-329",
        cwe_name: "Generation of Predictable IV with CBC Mode",
        owasp_top10: "A02:2021-Cryptographic Failures",
        cwe_top25_rank: None,
        fix_summary: "Generate a fresh cryptographically random IV/nonce per encryption operation using OS CSPRNG.",
        fix_example: "iv = os.urandom(12)  # unique per AES-GCM encryption",
    },
    CweComplianceMeta {
        cwe_id: "CWE-330",
        cwe_name: "Use of Insufficiently Random Values",
        owasp_top10: "A02:2021-Cryptographic Failures",
        cwe_top25_rank: None,
        fix_summary: "Use cryptographically secure random generators (`secrets`, `crypto.randomBytes`, `SecureRandom`, `crypto/rand`).",
        fix_example: "token = secrets.token_urlsafe(32)",
    },
    CweComplianceMeta {
        cwe_id: "CWE-338",
        cwe_name: "Use of Cryptographically Weak Pseudo-Random Number Generator (PRNG)",
        owasp_top10: "A02:2021-Cryptographic Failures",
        cwe_top25_rank: None,
        fix_summary: "Use `crypto/rand` instead of `math/rand` for security tokens, nonces, and session IDs.",
        fix_example: "import \"crypto/rand\"; _, err := rand.Read(buf)",
    },
    CweComplianceMeta {
        cwe_id: "CWE-345",
        cwe_name: "Insufficient Verification of Data Authenticity",
        owasp_top10: "A08:2021-Software and Data Integrity Failures",
        cwe_top25_rank: None,
        fix_summary: "Sign container images with Cosign/Notation and attach verifiable SLSA provenance via OCI Referrers.",
        fix_example: "cosign sign --yes <registry>/<image>@sha256:<digest>",
    },
    CweComplianceMeta {
        cwe_id: "CWE-347",
        cwe_name: "Improper Verification of Cryptographic Signature",
        owasp_top10: "A02:2021-Cryptographic Failures",
        cwe_top25_rank: None,
        fix_summary: "Enforce JWT signature verification with an explicit non-'none' algorithm allowlist (e.g. RS256/ES256).",
        fix_example: "jwt.decode(token, public_key, algorithms=[\"RS256\"])",
    },
    CweComplianceMeta {
        cwe_id: "CWE-352",
        cwe_name: "Cross-Site Request Forgery (CSRF)",
        owasp_top10: "A01:2021-Broken Access Control",
        cwe_top25_rank: Some(4),
        fix_summary: "Keep CSRF middleware enabled on cookie-authenticated endpoints and enforce SameSite=Lax/Strict cookies.",
        fix_example: "Remove @csrf_exempt / csrf().disable() and require synchronizer token validation.",
    },
    CweComplianceMeta {
        cwe_id: "CWE-369",
        cwe_name: "Divide By Zero",
        owasp_top10: "A04:2021-Insecure Design",
        cwe_top25_rank: None,
        fix_summary: "Guard denominators against zero before performing integer division.",
        fix_example: "if denom == 0 { return Err(Error::InvalidDivisor); }",
    },
    CweComplianceMeta {
        cwe_id: "CWE-377",
        cwe_name: "Insecure Temporary File",
        owasp_top10: "A01:2021-Broken Access Control",
        cwe_top25_rank: None,
        fix_summary: "Use atomic exclusive temporary file creation (`NamedTemporaryFile` / `os.CreateTemp`) instead of `mktemp`.",
        fix_example: "with tempfile.NamedTemporaryFile(delete=True) as tmp:",
    },
    CweComplianceMeta {
        cwe_id: "CWE-400",
        cwe_name: "Uncontrolled Resource Consumption",
        owasp_top10: "A05:2021-Security Misconfiguration",
        cwe_top25_rank: Some(23),
        fix_summary: "Configure explicit ReadHeaderTimeout/IdleTimeout and request size limits on HTTP servers.",
        fix_example: "&http.Server{Addr: addr, ReadHeaderTimeout: 5 * time.Second}",
    },
    CweComplianceMeta {
        cwe_id: "CWE-415",
        cwe_name: "Double Free",
        owasp_top10: "A06:2021-Vulnerable and Outdated Components",
        cwe_top25_rank: None,
        fix_summary: "Nullify freed pointers or enforce single ownership (RAII) so memory is released at most once.",
        fix_example: "free(ptr); ptr = NULL;",
    },
    CweComplianceMeta {
        cwe_id: "CWE-416",
        cwe_name: "Use After Free",
        owasp_top10: "A06:2021-Vulnerable and Outdated Components",
        cwe_top25_rank: Some(8),
        fix_summary: "Eliminate pointer dereferences after deallocation; manage object lifetimes with RAII/smart pointers.",
        fix_example: "Drop references before freeing or migrate to safe Rust ownership.",
    },
    CweComplianceMeta {
        cwe_id: "CWE-426",
        cwe_name: "Untrusted Search Path",
        owasp_top10: "A08:2021-Software and Data Integrity Failures",
        cwe_top25_rank: None,
        fix_summary: "Remove writable/relative DT_RPATH entries from ELF binaries and use immutable system library paths.",
        fix_example: "Link without `-Wl,-rpath,.` or use `-Wl,--enable-new-dtags`.",
    },
    CweComplianceMeta {
        cwe_id: "CWE-434",
        cwe_name: "Unrestricted Upload of File with Dangerous Type",
        owasp_top10: "A04:2021-Insecure Design",
        cwe_top25_rank: Some(10),
        fix_summary: "Sanitize filenames with basename/UUID, validate MIME/magic bytes against an allowlist, and store outside webroot.",
        fix_example: "safe_name = f\"{uuid.uuid4()}.{allowed_ext}\"; f.save(UPLOAD_DIR / safe_name)",
    },
    CweComplianceMeta {
        cwe_id: "CWE-494",
        cwe_name: "Download of Code Without Integrity Check",
        owasp_top10: "A08:2021-Software and Data Integrity Failures",
        cwe_top25_rank: None,
        fix_summary: "Verify SHA-256 checksums or cryptographic signatures before executing downloaded installers or artifacts.",
        fix_example: "curl -fsSL <url> -o pkg.tar.gz && echo '<sha256>  pkg.tar.gz' | sha256sum -c -",
    },
    CweComplianceMeta {
        cwe_id: "CWE-502",
        cwe_name: "Deserialization of Untrusted Data",
        owasp_top10: "A08:2021-Software and Data Integrity Failures",
        cwe_top25_rank: Some(15),
        fix_summary: "Replace pickle/unsafe YAML/ObjectInputStream with strict JSON or `yaml.safe_load` schema validation.",
        fix_example: "data = yaml.safe_load(raw_text)",
    },
    CweComplianceMeta {
        cwe_id: "CWE-506",
        cwe_name: "Embedded Malicious Code",
        owasp_top10: "A08:2021-Software and Data Integrity Failures",
        cwe_top25_rank: None,
        fix_summary: "Remove unauthorized cron jobs, startup hooks, and unexpected persistence scripts from container layers.",
        fix_example: "Audit /etc/cron* and rebuild from a clean minimal distroless base image.",
    },
    CweComplianceMeta {
        cwe_id: "CWE-532",
        cwe_name: "Insertion of Sensitive Information into Log File",
        owasp_top10: "A09:2021-Security Logging and Monitoring Failures",
        cwe_top25_rank: None,
        fix_summary: "Redact passwords, API keys, tokens, and Authorization headers before writing application logs.",
        fix_example: "logger.info(\"auth ok for user=%s\", user_id)  # never log secret/token",
    },
    CweComplianceMeta {
        cwe_id: "CWE-601",
        cwe_name: "URL Redirection to Untrusted Site ('Open Redirect')",
        owasp_top10: "A01:2021-Broken Access Control",
        cwe_top25_rank: None,
        fix_summary: "Validate redirect targets against an allowlist of relative paths or trusted origins.",
        fix_example: "if not next_url.startswith('/') or next_url.startswith('//'): next_url = '/'",
    },
    CweComplianceMeta {
        cwe_id: "CWE-611",
        cwe_name: "Improper Restriction of XML External Entity Reference ('XXE')",
        owasp_top10: "A05:2021-Security Misconfiguration",
        cwe_top25_rank: None,
        fix_summary: "Disable DOCTYPE/external entities or use `defusedxml` / `FEATURE_SECURE_PROCESSING`.",
        fix_example: "from defusedxml.ElementTree import fromstring",
    },
    CweComplianceMeta {
        cwe_id: "CWE-614",
        cwe_name: "Sensitive Cookie in HTTPS Session Without 'Secure' Attribute",
        owasp_top10: "A05:2021-Security Misconfiguration",
        cwe_top25_rank: None,
        fix_summary: "Set Secure, HttpOnly, and SameSite attributes on all session/sensitive cookies.",
        fix_example: "resp.set_cookie(\"sid\", val, secure=True, httponly=True, samesite=\"Lax\")",
    },
    CweComplianceMeta {
        cwe_id: "CWE-643",
        cwe_name: "Improper Neutralization of Data within XPath Expressions ('XPath Injection')",
        owasp_top10: "A03:2021-Injection",
        cwe_top25_rank: None,
        fix_summary: "Use parameterized XPath variables instead of concatenating untrusted strings into queries.",
        fix_example: "tree.xpath(\"//user[@name=$u]\", u=username)",
    },
    CweComplianceMeta {
        cwe_id: "CWE-693",
        cwe_name: "Protection Mechanism Failure",
        owasp_top10: "A05:2021-Security Misconfiguration",
        cwe_top25_rank: None,
        fix_summary: "Compile ELF binaries with NX, PIE, Full RELRO (`-Wl,-z,relro,-z,now`), and Stack Canary (`-fstack-protector-strong`).",
        fix_example: "CFLAGS=\"-fPIE -fstack-protector-strong\" LDFLAGS=\"-pie -Wl,-z,relro,-z,now\"",
    },
    CweComplianceMeta {
        cwe_id: "CWE-798",
        cwe_name: "Use of Hard-coded Credentials",
        owasp_top10: "A07:2021-Identification and Authentication Failures",
        cwe_top25_rank: Some(14),
        fix_summary: "Move secrets to a secret manager (Azure Key Vault) and rotate any exposed credentials immediately.",
        fix_example: "secret = os.environ[\"JWT_SIGNING_KEY\"]  # provisioned via Key Vault",
    },
    CweComplianceMeta {
        cwe_id: "CWE-829",
        cwe_name: "Inclusion of Functionality from Untrusted Control Sphere",
        owasp_top10: "A08:2021-Software and Data Integrity Failures",
        cwe_top25_rank: None,
        fix_summary: "Pin GitHub Actions to immutable 40-character commit SHAs and scope workflow permissions to least privilege.",
        fix_example: "uses: actions/checkout@11bd71901bbe5b1630ceea73d27597364c9af683 # v4.2.2",
    },
    CweComplianceMeta {
        cwe_id: "CWE-915",
        cwe_name: "Improperly Controlled Modification of Dynamically-Determined Object Attributes ('Mass Assignment')",
        owasp_top10: "A08:2021-Software and Data Integrity Failures",
        cwe_top25_rank: None,
        fix_summary: "Explicitly allowlist editable fields/DTO properties instead of binding raw request payloads.",
        fix_example: "fields = [\"display_name\", \"email\"]  # never fields = '__all__'",
    },
    CweComplianceMeta {
        cwe_id: "CWE-916",
        cwe_name: "Use of Password Hash With Insufficient Computational Effort",
        owasp_top10: "A02:2021-Cryptographic Failures",
        cwe_top25_rank: None,
        fix_summary: "Use Argon2id or PBKDF2-HMAC-SHA256 with >= 600,000 iterations per OWASP Password Storage guidance.",
        fix_example: "hashlib.pbkdf2_hmac(\"sha256\", pw, salt, 600_000)",
    },
    CweComplianceMeta {
        cwe_id: "CWE-917",
        cwe_name: "Improper Neutralization of Special Elements used in an Expression Language Statement",
        owasp_top10: "A03:2021-Injection",
        cwe_top25_rank: None,
        fix_summary: "Use `SimpleEvaluationContext` or avoid evaluating untrusted user input as SpEL/OGNL expressions.",
        fix_example: "parser.parseExpression(expr).getValue(SimpleEvaluationContext.forReadOnlyDataBinding().build())",
    },
    CweComplianceMeta {
        cwe_id: "CWE-918",
        cwe_name: "Server-Side Request Forgery (SSRF)",
        owasp_top10: "A10:2021-Server-Side Request Forgery",
        cwe_top25_rank: Some(19),
        fix_summary: "Validate destination host/IP against an explicit allowlist and block loopback/link-local/IMDS (169.254.169.254).",
        fix_example: "assert parsed.hostname in ALLOWED_HOSTS and not ip.is_private",
    },
    CweComplianceMeta {
        cwe_id: "CWE-942",
        cwe_name: "Permissive Cross-domain Policy with Untrusted Domains",
        owasp_top10: "A05:2021-Security Misconfiguration",
        cwe_top25_rank: None,
        fix_summary: "Replace wildcard '*' origin with an explicit trusted origin allowlist when credentials are enabled.",
        fix_example: "cors({ origin: [\"https://console.example.com\"], credentials: true })",
    },
    CweComplianceMeta {
        cwe_id: "CWE-943",
        cwe_name: "Improper Neutralization of Special Elements in Data Query Logic ('NoSQL Injection')",
        owasp_top10: "A03:2021-Injection",
        cwe_top25_rank: None,
        fix_summary: "Coerce query parameters to primitive strings/numbers and forbid untrusted `$where`/`$regex` operators.",
        fix_example: "collection.find_one({\"username\": str(user_input)})",
    },
    CweComplianceMeta {
        cwe_id: "CWE-1321",
        cwe_name: "Improperly Controlled Modification of Object Prototype Attributes ('Prototype Pollution')",
        owasp_top10: "A08:2021-Software and Data Integrity Failures",
        cwe_top25_rank: None,
        fix_summary: "Reject `__proto__`, `constructor`, and `prototype` keys or use `Object.create(null)` / `Map`.",
        fix_example: "if (key === '__proto__' || key === 'constructor' || key === 'prototype') continue;",
    },
    CweComplianceMeta {
        cwe_id: "CWE-1333",
        cwe_name: "Inefficient Regular Expression Complexity ('ReDoS')",
        owasp_top10: "A06:2021-Vulnerable and Outdated Components",
        cwe_top25_rank: None,
        fix_summary: "Eliminate nested quantifiers (`(a+)+`) or use a linear-time regex engine (`re2` / Rust `regex`).",
        fix_example: "Use atomic/non-overlapping character classes instead of nested `+`/`*` groups.",
    },
    CweComplianceMeta {
        cwe_id: "CWE-1336",
        cwe_name: "Improper Neutralization of Special Elements Used in a Template Engine ('SSTI')",
        owasp_top10: "A03:2021-Injection",
        cwe_top25_rank: None,
        fix_summary: "Render static template files with autoescaping enabled and pass user input strictly as template context variables.",
        fix_example: "render_template(\"greeting.html\", name=user_input)",
    },
    CweComplianceMeta {
        cwe_id: "CWE-1357",
        cwe_name: "Reliance on Insufficiently Trustworthy Component",
        owasp_top10: "A06:2021-Vulnerable and Outdated Components",
        cwe_top25_rank: None,
        fix_summary: "Pin exact package versions with cryptographic lockfiles, verify SBOM completeness, and use HTTPS registries.",
        fix_example: "Pin exact version in lockfile and regenerate signed CycloneDX 1.5 / SPDX 2.3 SBOM.",
    },
    CweComplianceMeta {
        cwe_id: "CWE-1395",
        cwe_name: "Dependency on Vulnerable Third-Party Component",
        owasp_top10: "A06:2021-Vulnerable and Outdated Components",
        cwe_top25_rank: None,
        fix_summary: "Upgrade the affected component to the patched version (prioritizing CISA KEV and code-reachable findings).",
        fix_example: "Bump package to the fixed version reported by FDAI SCA/Image scanner.",
    },
    // ── Wave-11: Completing 25/25 CWE Top 25 (100%) + OWASP LLM Top 10 + Cloud IaC & Web Hygiene ──
    CweComplianceMeta {
        cwe_id: "CWE-787",
        cwe_name: "Out-of-bounds Write",
        owasp_top10: "A06:2021-Vulnerable and Outdated Components",
        cwe_top25_rank: Some(2),
        fix_summary: "Enforce strict destination bounds checks or use safe Rust slices instead of raw pointer writes (`from_raw_parts_mut`/`set_len`/`memcpy`).",
        fix_example: "dst.get_mut(..n).ok_or(Error::OutOfBounds)?.copy_from_slice(&src[..n]);",
    },
    CweComplianceMeta {
        cwe_id: "CWE-125",
        cwe_name: "Out-of-bounds Read",
        owasp_top10: "A06:2021-Vulnerable and Outdated Components",
        cwe_top25_rank: Some(6),
        fix_summary: "Replace unchecked indexing (`get_unchecked`) with bounds-checked `.get()` access.",
        fix_example: "let val = slice.get(idx).ok_or(Error::IndexOutOfBounds)?;",
    },
    CweComplianceMeta {
        cwe_id: "CWE-862",
        cwe_name: "Missing Authorization",
        owasp_top10: "A01:2021-Broken Access Control",
        cwe_top25_rank: Some(9),
        fix_summary: "Verify object ownership (`owner_id == current_user.id`) or tenant scope before returning or mutating resources.",
        fix_example: "record = db.find_one({\"id\": req_id, \"tenant_id\": current_user.tenant_id})",
    },
    CweComplianceMeta {
        cwe_id: "CWE-77",
        cwe_name: "Improper Neutralization of Special Elements used in a Command ('Command Injection')",
        owasp_top10: "A03:2021-Injection",
        cwe_top25_rank: Some(12),
        fix_summary: "Avoid invoking command interpreters (`sh -c`) with dynamic input; pass validated argv arrays directly.",
        fix_example: "Command::new(\"/usr/bin/git\").args([\"status\", \"--short\"])",
    },
    CweComplianceMeta {
        cwe_id: "CWE-269",
        cwe_name: "Improper Privilege Management",
        owasp_top10: "A04:2021-Insecure Design",
        cwe_top25_rank: Some(16),
        fix_summary: "Enforce least privilege; never set `0777` world-writable permissions or `umask(0)`.",
        fix_example: "os.chmod(path, 0o600)  # owner read/write only",
    },
    CweComplianceMeta {
        cwe_id: "CWE-863",
        cwe_name: "Incorrect Authorization",
        owasp_top10: "A01:2021-Broken Access Control",
        cwe_top25_rank: Some(18),
        fix_summary: "Validate role and resource-level RBAC claims server-side rather than trusting client-supplied role flags.",
        fix_example: "require_permission(ctx.principal, \"secrets:read\", resource_id)",
    },
    CweComplianceMeta {
        cwe_id: "CWE-476",
        cwe_name: "NULL Pointer Dereference",
        owasp_top10: "A06:2021-Vulnerable and Outdated Components",
        cwe_top25_rank: Some(21),
        fix_summary: "Always check allocation/lookup pointers (`if (ptr == NULL) return -1;`) before dereferencing.",
        fix_example: "char *p = malloc(n); if (!p) { return -1; }",
    },
    CweComplianceMeta {
        cwe_id: "CWE-190",
        cwe_name: "Integer Overflow or Wraparound",
        owasp_top10: "A04:2021-Insecure Design",
        cwe_top25_rank: Some(22),
        fix_summary: "Use checked multiplication (`calloc` or `checked_mul`) before allocating memory buffers.",
        fix_example: "void *buf = calloc(count, sizeof(item_t));",
    },
    CweComplianceMeta {
        cwe_id: "CWE-20",
        cwe_name: "Improper Input Validation",
        owasp_top10: "A03:2021-Injection",
        cwe_top25_rank: Some(24),
        fix_summary: "Validate external input against a strict allowlist schema, type bounds, and maximum length before processing.",
        fix_example: "validated = SchemaModel.model_validate(payload)",
    },
    CweComplianceMeta {
        cwe_id: "CWE-74",
        cwe_name: "Improper Neutralization of Special Elements in Output Used by a Downstream Component ('Prompt / Injection')",
        owasp_top10: "LLM01:2025-Prompt Injection",
        cwe_top25_rank: None,
        fix_summary: "Separate untrusted user text into dedicated user-role message blocks, apply structural delimiters/guardrails, and never interpolate untrusted input into system prompts.",
        fix_example: "messages=[{\"role\": \"system\", \"content\": STATIC_POLICY}, {\"role\": \"user\", \"content\": user_text}]",
    },
    CweComplianceMeta {
        cwe_id: "CWE-113",
        cwe_name: "Improper Neutralization of CRLF Sequences in HTTP Headers ('HTTP Request/Response Splitting')",
        owasp_top10: "A03:2021-Injection",
        cwe_top25_rank: None,
        fix_summary: "Strip `\\r` and `\\n` characters or validate header values against RFC 7230 token rules before setting HTTP headers.",
        fix_example: "safe_val = val.replace(\"\\r\", \"\").replace(\"\\n\", \"\"); res.setHeader(\"X-Trace\", safe_val)",
    },
    CweComplianceMeta {
        cwe_id: "CWE-284",
        cwe_name: "Improper Access Control",
        owasp_top10: "A01:2021-Broken Access Control",
        cwe_top25_rank: None,
        fix_summary: "Replace wildcard IAM/K8s RBAC (`verbs: [\"*\"]`, `resources: [\"*\"]`) and public blob/storage access with least-privilege scoped rules.",
        fix_example: "verbs: [\"get\", \"list\"]; allow_nested_items_to_be_public = false",
    },
    CweComplianceMeta {
        cwe_id: "CWE-285",
        cwe_name: "Improper Authorization ('LLM06 Excessive Agency')",
        owasp_top10: "LLM06:2025-Excessive Agency",
        cwe_top25_rank: None,
        fix_summary: "Restrict autonomous agent/MCP tools to an explicit allowlist and require human-in-the-loop approval for state mutations.",
        fix_example: "require_human_approval(tool_call) if tool_call.mutates_state else execute_readonly(tool_call)",
    },
    CweComplianceMeta {
        cwe_id: "CWE-319",
        cwe_name: "Cleartext Transmission of Sensitive Information",
        owasp_top10: "A02:2021-Cryptographic Failures",
        cwe_top25_rank: None,
        fix_summary: "Enforce HTTPS and TLS 1.2+ (`min_tls_version = \"TLS1_2\"`) for all API calls, credentials, and cloud storage endpoints.",
        fix_example: "min_tls_version = \"TLS1_2\"  # never send credentials over http://",
    },
    CweComplianceMeta {
        cwe_id: "CWE-362",
        cwe_name: "Concurrent Execution using Shared Resource with Improper Synchronization ('TOCTOU Race Condition')",
        owasp_top10: "A04:2021-Insecure Design",
        cwe_top25_rank: None,
        fix_summary: "Use atomic exclusive creation (`open(p, 'x')` / `OpenOptions::create_new(true)`) instead of check-then-act `exists()` + `open()`.",
        fix_example: "with open(path, \"x\", encoding=\"utf-8\") as f: f.write(data)",
    },
    CweComplianceMeta {
        cwe_id: "CWE-639",
        cwe_name: "Authorization Bypass Through User-Controlled Key ('IDOR / BOLA')",
        owasp_top10: "A01:2021-Broken Access Control",
        cwe_top25_rank: None,
        fix_summary: "Scope database lookups by both object ID and authenticated principal (`WHERE id = $1 AND owner_id = $2`).",
        fix_example: "obj = repo.find_by_id_and_owner(req.params.id, req.user.id)",
    },
    CweComplianceMeta {
        cwe_id: "CWE-770",
        cwe_name: "Allocation of Resources Without Limits or Throttling",
        owasp_top10: "A05:2021-Security Misconfiguration",
        cwe_top25_rank: None,
        fix_summary: "Enforce explicit byte size caps (`limits: { fileSize }`, `DefaultBodyLimit::max`, `.take(MAX_BYTES)`) on untrusted uploads and streams.",
        fix_example: "const upload = multer({ limits: { fileSize: 5 * 1024 * 1024 } });",
    },
    CweComplianceMeta {
        cwe_id: "CWE-1004",
        cwe_name: "Sensitive Cookie Without 'HttpOnly' Flag",
        owasp_top10: "A05:2021-Security Misconfiguration",
        cwe_top25_rank: None,
        fix_summary: "Set `httponly=True` on all session and authentication cookies to prevent XSS token theft.",
        fix_example: "resp.set_cookie(\"sid\", val, secure=True, httponly=True, samesite=\"Strict\")",
    },
    CweComplianceMeta {
        cwe_id: "CWE-1021",
        cwe_name: "Improper Restriction of Rendered UI Layers or Frames ('Clickjacking')",
        owasp_top10: "A05:2021-Security Misconfiguration",
        cwe_top25_rank: None,
        fix_summary: "Set `Content-Security-Policy: frame-ancestors 'none'` and `X-Frame-Options: DENY` headers.",
        fix_example: "res.setHeader(\"Content-Security-Policy\", \"frame-ancestors 'none'\");",
    },
    CweComplianceMeta {
        cwe_id: "CWE-1275",
        cwe_name: "Sensitive Cookie with Improper SameSite Attribute",
        owasp_top10: "A01:2021-Broken Access Control",
        cwe_top25_rank: None,
        fix_summary: "Set `SameSite=Lax` or `SameSite=Strict` on authentication cookies to mitigate CSRF.",
        fix_example: "resp.set_cookie(\"sid\", val, secure=True, httponly=True, samesite=\"Lax\")",
    },
    // ── Wave-12: OWASP API Top 10 (10/10), OWASP LLM Top 10 (10/10), Deep Crypto/TLS, CIS Cloud/K8s IaC (104 CWEs) ──
    CweComplianceMeta {
        cwe_id: "CWE-23",
        cwe_name: "Relative Path Traversal",
        owasp_top10: "A01:2021-Broken Access Control",
        cwe_top25_rank: None,
        fix_summary: "Canonicalize paths with `realpath`/`fs::canonicalize` and verify prefix containment under the allowed base directory.",
        fix_example: "let target = base.join(rel).canonicalize()?; ensure!(target.starts_with(&base));",
    },
    CweComplianceMeta {
        cwe_id: "CWE-36",
        cwe_name: "Absolute Path Traversal",
        owasp_top10: "A01:2021-Broken Access Control",
        cwe_top25_rank: None,
        fix_summary: "Reject leading path separators and drive roots before resolving user-provided filenames.",
        fix_example: "if Path::new(name).is_absolute() { return Err(Error::InvalidPath); }",
    },
    CweComplianceMeta {
        cwe_id: "CWE-73",
        cwe_name: "External Control of File Name or Path",
        owasp_top10: "A01:2021-Broken Access Control",
        cwe_top25_rank: None,
        fix_summary: "Map user file keys through an internal allowlist or UUID lookup rather than interpolating filenames directly.",
        fix_example: "let safe_path = allowed_files.get(&file_key).ok_or(Error::Forbidden)?;",
    },
    CweComplianceMeta {
        cwe_id: "CWE-91",
        cwe_name: "XML Injection (aka Blind XPath Injection)",
        owasp_top10: "A03:2021-Injection",
        cwe_top25_rank: None,
        fix_summary: "Build XML documents with structured serializer APIs instead of string concatenation.",
        fix_example: "xml_writer.write_text_element(\"user\", &user_name)?;",
    },
    CweComplianceMeta {
        cwe_id: "CWE-95",
        cwe_name: "Improper Neutralization of Directives in Dynamically Evaluated Code ('Eval Injection')",
        owasp_top10: "A03:2021-Injection",
        cwe_top25_rank: None,
        fix_summary: "Never pass untrusted or LLM-generated strings to `eval`/`exec`; parse structured JSON or AST literals instead.",
        fix_example: "data = json.loads(raw_payload)",
    },
    CweComplianceMeta {
        cwe_id: "CWE-99",
        cwe_name: "Improper Control of Resource Identifiers ('Resource Injection')",
        owasp_top10: "A03:2021-Injection",
        cwe_top25_rank: None,
        fix_summary: "Validate resource handles, socket addresses, and queue names against an explicit server-side allowlist.",
        fix_example: "let endpoint = ALLOWED_ENDPOINTS.get(&name).ok_or(Error::InvalidTarget)?;",
    },
    CweComplianceMeta {
        cwe_id: "CWE-116",
        cwe_name: "Improper Encoding or Escaping of Output",
        owasp_top10: "A03:2021-Injection",
        cwe_top25_rank: None,
        fix_summary: "Apply context-appropriate output encoding (HTML, JS, URL, SQL) before emitting untrusted data.",
        fix_example: "html.escape(value, quote=True)",
    },
    CweComplianceMeta {
        cwe_id: "CWE-129",
        cwe_name: "Improper Validation of Array Index",
        owasp_top10: "A04:2021-Insecure Design",
        cwe_top25_rank: None,
        fix_summary: "Check array indices against `[0, len)` bounds using safe `.get(idx)` accessors.",
        fix_example: "let item = items.get(idx).ok_or(Error::IndexOutOfRange)?;",
    },
    CweComplianceMeta {
        cwe_id: "CWE-191",
        cwe_name: "Integer Underflow (Wrap or Wraparound)",
        owasp_top10: "A04:2021-Insecure Design",
        cwe_top25_rank: None,
        fix_summary: "Use `checked_sub` or `saturating_sub` for buffer lengths, balances, and offsets.",
        fix_example: "let rem = total.checked_sub(delta).ok_or(Error::Underflow)?;",
    },
    CweComplianceMeta {
        cwe_id: "CWE-215",
        cwe_name: "Insertion of Sensitive Information Into Debugging Code",
        owasp_top10: "A05:2021-Security Misconfiguration",
        cwe_top25_rank: None,
        fix_summary: "Disable `/actuator/heapdump`, `/actuator/env`, and `/debug/pprof` on external production listeners.",
        fix_example: "management.endpoints.web.exposure.include=health,info",
    },
    CweComplianceMeta {
        cwe_id: "CWE-252",
        cwe_name: "Unchecked Return Value",
        owasp_top10: "A04:2021-Insecure Design",
        cwe_top25_rank: None,
        fix_summary: "Always inspect security-critical return values and `Result` statuses rather than discarding failures.",
        fix_example: "verify_signature(&payload, &sig)?;",
    },
    CweComplianceMeta {
        cwe_id: "CWE-259",
        cwe_name: "Use of Hard-coded Password",
        owasp_top10: "A07:2021-Identification and Authentication Failures",
        cwe_top25_rank: None,
        fix_summary: "Load credentials from Managed Identity, Azure Key Vault, or runtime secret stores.",
        fix_example: "let pw = secret_client.get_secret(\"db-password\").await?;",
    },
    CweComplianceMeta {
        cwe_id: "CWE-297",
        cwe_name: "Improper Validation of Certificate with Host Mismatch",
        owasp_top10: "A07:2021-Identification and Authentication Failures",
        cwe_top25_rank: None,
        fix_summary: "Keep TLS certificate chain and hostname verification (`check_hostname = True`, `rejectUnauthorized: true`) enabled.",
        fix_example: "ctx.check_hostname = True; ctx.verify_mode = ssl.CERT_REQUIRED",
    },
    CweComplianceMeta {
        cwe_id: "CWE-307",
        cwe_name: "Improper Restriction of Excessive Authentication Attempts",
        owasp_top10: "A07:2021-Identification and Authentication Failures",
        cwe_top25_rank: None,
        fix_summary: "Enforce per-IP and per-account rate limiting and exponential backoff on authentication endpoints.",
        fix_example: "app.use(\"/api/login\", rateLimit({ windowMs: 60_000, max: 10 }));",
    },
    CweComplianceMeta {
        cwe_id: "CWE-311",
        cwe_name: "Missing Encryption of Sensitive Data",
        owasp_top10: "A02:2021-Cryptographic Failures",
        cwe_top25_rank: None,
        fix_summary: "Encrypt sensitive data at rest with AEAD ciphers (AES-256-GCM / ChaCha20-Poly1305) and managed keys.",
        fix_example: "cipher.encrypt(nonce, plaintext)",
    },
    CweComplianceMeta {
        cwe_id: "CWE-321",
        cwe_name: "Use of Hard-coded Cryptographic Key",
        owasp_top10: "A02:2021-Cryptographic Failures",
        cwe_top25_rank: None,
        fix_summary: "Provision cryptographic signing and encryption keys from KMS/Key Vault with rotation enabled.",
        fix_example: "let key = kms.load_active_key(\"jwt-signing-key\").await?;",
    },
    CweComplianceMeta {
        cwe_id: "CWE-326",
        cwe_name: "Inadequate Encryption Strength",
        owasp_top10: "A02:2021-Cryptographic Failures",
        cwe_top25_rank: None,
        fix_summary: "Use RSA >= 2048 bits (prefer 3072/4096), P-256/P-384/Ed25519 curves, and >= 256-bit symmetric keys.",
        fix_example: "rsa.generate_private_key(public_exponent=65537, key_size=4096)",
    },
    CweComplianceMeta {
        cwe_id: "CWE-337",
        cwe_name: "Predictable Seed in Pseudo-Random Number Generator (PRNG)",
        owasp_top10: "A02:2021-Cryptographic Failures",
        cwe_top25_rank: None,
        fix_summary: "Never seed security PRNGs with constants or timestamps; use OS CSPRNG (`secrets`, `OsRng`, `crypto.randomBytes`).",
        fix_example: "token = secrets.token_urlsafe(32)",
    },
    CweComplianceMeta {
        cwe_id: "CWE-346",
        cwe_name: "Origin Validation Error",
        owasp_top10: "A01:2021-Broken Access Control",
        cwe_top25_rank: None,
        fix_summary: "Validate WebSocket and CORS `Origin` headers against a strict exact-match origin allowlist.",
        fix_example: "CheckOrigin: func(r *http.Request) bool { return allowedOrigins[r.Header.Get(\"Origin\")] }",
    },
    CweComplianceMeta {
        cwe_id: "CWE-384",
        cwe_name: "Session Fixation",
        owasp_top10: "A07:2021-Identification and Authentication Failures",
        cwe_top25_rank: None,
        fix_summary: "Regenerate the session identifier immediately after authentication or privilege elevation.",
        fix_example: "req.session.regenerate(() => res.json({ ok: true }));",
    },
    CweComplianceMeta {
        cwe_id: "CWE-522",
        cwe_name: "Insufficiently Protected Credentials",
        owasp_top10: "A07:2021-Identification and Authentication Failures",
        cwe_top25_rank: None,
        fix_summary: "Store credentials salted with Argon2id/bcrypt (>=12 rounds) and transmit only over TLS 1.2+.",
        fix_example: "bcrypt.hashpw(password.encode(), bcrypt.gensalt(rounds=12))",
    },
    CweComplianceMeta {
        cwe_id: "CWE-613",
        cwe_name: "Insufficient Session Expiration",
        owasp_top10: "A07:2021-Identification and Authentication Failures",
        cwe_top25_rank: None,
        fix_summary: "Enforce bounded idle and absolute session/JWT expiration times and validate `exp` on every request.",
        fix_example: "jwt.verify(token, pubKey, { algorithms: [\"RS256\"], maxAge: \"1h\" })",
    },
    CweComplianceMeta {
        cwe_id: "CWE-732",
        cwe_name: "Incorrect Permission Assignment for Critical Resource",
        owasp_top10: "A01:2021-Broken Access Control",
        cwe_top25_rank: None,
        fix_summary: "Set `readOnlyRootFilesystem: true` on Kubernetes containers and restrict sensitive files to `0600`.",
        fix_example: "securityContext: { readOnlyRootFilesystem: true, runAsNonRoot: true }",
    },
    CweComplianceMeta {
        cwe_id: "CWE-754",
        cwe_name: "Improper Check for Unusual or Exceptional Conditions",
        owasp_top10: "LLM09:2025-Misinformation",
        cwe_top25_rank: None,
        fix_summary: "Require grounding verification, citations, and fail-closed validation before automated high-stakes actions.",
        fix_example: "run_advisor(prompt, grounding=True, verify_citations=True)",
    },
    CweComplianceMeta {
        cwe_id: "CWE-776",
        cwe_name: "Improper Restriction of Recursive Entity References in DTDs ('XML Entity Expansion')",
        owasp_top10: "A05:2021-Security Misconfiguration",
        cwe_top25_rank: None,
        fix_summary: "Disable DTD processing and external entities in all XML parsers (`defusedxml`, `disallow-doctype-decl`).",
        fix_example: "from defusedxml import ElementTree as ET; ET.fromstring(xml_data)",
    },
    CweComplianceMeta {
        cwe_id: "CWE-780",
        cwe_name: "Use of RSA Algorithm without OAEP",
        owasp_top10: "A02:2021-Cryptographic Failures",
        cwe_top25_rank: None,
        fix_summary: "Replace legacy RSA PKCS#1 v1.5 encryption padding with RSA-OAEP (SHA-256) to prevent Bleichenbacher oracles.",
        fix_example: "pub.encrypt(msg, padding.OAEP(mgf=padding.MGF1(hashes.SHA256()), algorithm=hashes.SHA256(), label=None))",
    },
    CweComplianceMeta {
        cwe_id: "CWE-799",
        cwe_name: "Improper Control of Interaction Frequency",
        owasp_top10: "API6:2023-Unrestricted Access to Sensitive Business Flows",
        cwe_top25_rank: None,
        fix_summary: "Protect sensitive business flows (checkout, redemption, transfers) with idempotency keys and abuse throttles.",
        fix_example: "redeem_coupon(code, idempotency_key=req.idempotency_key, idempotency_check=True)",
    },
    CweComplianceMeta {
        cwe_id: "CWE-1059",
        cwe_name: "Insufficient Technical Documentation ('Shadow / Deprecated API Inventory')",
        owasp_top10: "API9:2023-Improper Inventory Management",
        cwe_top25_rank: None,
        fix_summary: "Retire deprecated `/api/v0/` or shadow internal routes and enforce authentication on all registered endpoints.",
        fix_example: "router.use(\"/api/v1\", requireAuth); // remove deprecated v0 routes",
    },
    // ── Wave-13: Multi-Cloud CIS (AWS/GCP/Mesh), Supply-Chain/Multi-CI, Modern Backend Frameworks, OWASP MASVS Mobile & Serverless (128 CLI CWEs) ──
    CweComplianceMeta {
        cwe_id: "CWE-288",
        cwe_name: "Authentication Bypass Using an Alternate Path or Channel",
        owasp_top10: "A07:2021-Identification and Authentication Failures",
        cwe_top25_rank: None,
        fix_summary: "Enforce unified authentication middleware across all HTTP, gRPC, WebSocket, and debug entrypoints.",
        fix_example: "router.layer(require_unified_auth_layer())",
    },
    CweComplianceMeta {
        cwe_id: "CWE-290",
        cwe_name: "Authentication Bypass by Spoofing ('K8s externalIPs / hostAliases MITM')",
        owasp_top10: "A07:2021-Identification and Authentication Failures",
        cwe_top25_rank: None,
        fix_summary: "Disallow Kubernetes `externalIPs` and `hostAliases` via admission policy and enforce mTLS peer identity.",
        fix_example: "Remove spec.externalIPs and enforce PeerAuthentication mode: STRICT",
    },
    CweComplianceMeta {
        cwe_id: "CWE-302",
        cwe_name: "Authentication Bypass by Assumed-Immutable Data",
        owasp_top10: "A07:2021-Identification and Authentication Failures",
        cwe_top25_rank: None,
        fix_summary: "Verify cryptographically signed server tokens rather than client-controlled headers, cookies, or hidden form fields.",
        fix_example: "let claims = verify_jwt_rs256(&token, &jwks)?;",
    },
    CweComplianceMeta {
        cwe_id: "CWE-315",
        cwe_name: "Cleartext Storage of Sensitive Information in a Cookie",
        owasp_top10: "A02:2021-Cryptographic Failures",
        cwe_top25_rank: None,
        fix_summary: "Store only opaque random session identifiers in cookies rather than raw credentials or PII.",
        fix_example: "set_cookie(\"sid\", opaque_session_id, secure=True, httponly=True)",
    },
    CweComplianceMeta {
        cwe_id: "CWE-320",
        cwe_name: "Key Management Errors ('Missing KMS Rotation')",
        owasp_top10: "A02:2021-Cryptographic Failures",
        cwe_top25_rank: None,
        fix_summary: "Enable automatic cryptographic key rotation (`enable_key_rotation = true`) on all KMS/Key Vault keys.",
        fix_example: "enable_key_rotation = true",
    },
    CweComplianceMeta {
        cwe_id: "CWE-349",
        cwe_name: "Acceptance of Extraneous Untrusted Data With Trusted Data",
        owasp_top10: "A08:2021-Software and Data Integrity Failures",
        cwe_top25_rank: None,
        fix_summary: "Isolate untrusted artifact metadata and third-party webhook fields from signed payload envelopes.",
        fix_example: "verify_envelope_hmac(&signed_bytes, &header_sig)?;",
    },
    CweComplianceMeta {
        cwe_id: "CWE-489",
        cwe_name: "Active Debug Code ('Android debuggable / Production Debug')",
        owasp_top10: "A05:2021-Security Misconfiguration",
        cwe_top25_rank: None,
        fix_summary: "Set `android:debuggable=\"false\"` and `android:allowBackup=\"false\"` in release mobile manifests.",
        fix_example: "android:debuggable=\"false\" android:allowBackup=\"false\"",
    },
    CweComplianceMeta {
        cwe_id: "CWE-521",
        cwe_name: "Weak Password Requirements",
        owasp_top10: "A07:2021-Identification and Authentication Failures",
        cwe_top25_rank: None,
        fix_summary: "Enforce NIST SP 800-63B minimum length (>=12 chars), breached-password screening, and phishing-resistant MFA.",
        fix_example: "ensure!(password.len() >= 12 && !is_breached_password(password));",
    },
    CweComplianceMeta {
        cwe_id: "CWE-524",
        cwe_name: "Use of Cache Containing Sensitive Information",
        owasp_top10: "A05:2021-Security Misconfiguration",
        cwe_top25_rank: None,
        fix_summary: "Emit `Cache-Control: no-store` on all authenticated API and security evidence responses.",
        fix_example: "headers.insert(\"cache-control\", \"no-store\");",
    },
    CweComplianceMeta {
        cwe_id: "CWE-538",
        cwe_name: "Insertion of Sensitive Information into Externally-Accessible File or Directory",
        owasp_top10: "A01:2021-Broken Access Control",
        cwe_top25_rank: None,
        fix_summary: "Keep `.env`, `.npmrc`, backup archives, and debug dumps outside public web roots and container layers.",
        fix_example: "Add secrets and build artifacts to .dockerignore and .gitignore.",
    },
    CweComplianceMeta {
        cwe_id: "CWE-548",
        cwe_name: "Exposure of Information Through Directory Listing",
        owasp_top10: "A05:2021-Security Misconfiguration",
        cwe_top25_rank: None,
        fix_summary: "Disable automatic directory indexing on static file servers and reverse proxies.",
        fix_example: "autoindex off;",
    },
    CweComplianceMeta {
        cwe_id: "CWE-598",
        cwe_name: "Use of GET Request Method With Sensitive Query Strings",
        owasp_top10: "A02:2021-Cryptographic Failures",
        cwe_top25_rank: None,
        fix_summary: "Transmit access tokens, passwords, and API keys in Authorization headers or POST bodies rather than URL query strings.",
        fix_example: "Authorization: Bearer <token>  // never ?api_key=...",
    },
    CweComplianceMeta {
        cwe_id: "CWE-602",
        cwe_name: "Client-Side Enforcement of Server-Side Security",
        owasp_top10: "A04:2021-Insecure Design",
        cwe_top25_rank: None,
        fix_summary: "Enforce authorization, pricing, and quota checks exclusively on the server side.",
        fix_example: "let price = catalog.authoritative_price(item_id)?;",
    },
    CweComplianceMeta {
        cwe_id: "CWE-615",
        cwe_name: "Inclusion of Sensitive Information in Source Code Comments",
        owasp_top10: "A05:2021-Security Misconfiguration",
        cwe_top25_rank: None,
        fix_summary: "Remove internal credentials, endpoints, and customer identifiers from source comments and manifests.",
        fix_example: "Use generic placeholder docs without tokens or internal hostnames.",
    },
    CweComplianceMeta {
        cwe_id: "CWE-640",
        cwe_name: "Weak Password Recovery Mechanism for Forgotten Password",
        owasp_top10: "A07:2021-Identification and Authentication Failures",
        cwe_top25_rank: None,
        fix_summary: "Generate high-entropy single-use time-bounded reset tokens using a CSPRNG and invalidate after use.",
        fix_example: "token = secrets.token_urlsafe(32)  # 15m TTL, single-use",
    },
    CweComplianceMeta {
        cwe_id: "CWE-642",
        cwe_name: "External Control of Critical State Data",
        owasp_top10: "A04:2021-Insecure Design",
        cwe_top25_rank: None,
        fix_summary: "Derive workflow state transitions and tenant IDs from server-side signed sessions, not client payloads.",
        fix_example: "let tenant_id = auth_ctx.verified_tenant_id;",
    },
    CweComplianceMeta {
        cwe_id: "CWE-653",
        cwe_name: "Improper Isolation or Compartmentalization",
        owasp_top10: "A04:2021-Insecure Design",
        cwe_top25_rank: None,
        fix_summary: "Isolate multi-tenant storage, vector indices, and workloads with dedicated namespaces and network policies.",
        fix_example: "vector_store.search(q, filter={\"tenant_id\": ctx.tenant_id})",
    },
    CweComplianceMeta {
        cwe_id: "CWE-676",
        cwe_name: "Use of Potentially Dangerous Function",
        owasp_top10: "A06:2021-Vulnerable and Outdated Components",
        cwe_top25_rank: None,
        fix_summary: "Replace unsafe memory/shell primitives (`strcpy`, `gets`, `transmute_copy`) with bounds-checked safe APIs.",
        fix_example: "Use safe Rust slices or bounded snprintf/strlcpy.",
    },
    CweComplianceMeta {
        cwe_id: "CWE-749",
        cwe_name: "Exposed Dangerous Method or Function ('Android WebView JS Bridge')",
        owasp_top10: "A04:2021-Insecure Design",
        cwe_top25_rank: None,
        fix_summary: "Avoid exposing `@JavascriptInterface` to untrusted origins and disable universal file URL access in WebViews.",
        fix_example: "settings.setAllowUniversalAccessFromFileURLs(false);",
    },
    CweComplianceMeta {
        cwe_id: "CWE-757",
        cwe_name: "Selection of Less-Secure Algorithm During Negotiation ('Algorithm Downgrade')",
        owasp_top10: "A02:2021-Cryptographic Failures",
        cwe_top25_rank: None,
        fix_summary: "Pin strong cipher suites, TLS 1.2+/1.3, and strict mTLS (`mode: STRICT`) to prevent downgrade attacks.",
        fix_example: "PeerAuthentication.spec.mtls.mode: STRICT",
    },
    CweComplianceMeta {
        cwe_id: "CWE-778",
        cwe_name: "Insufficient Logging ('Disabled CloudTrail / Audit Logs')",
        owasp_top10: "A09:2021-Security Logging and Monitoring Failures",
        cwe_top25_rank: None,
        fix_summary: "Enable multi-region CloudTrail/Activity Log integrity validation and tamper-evident audit trails.",
        fix_example: "enable_logging = true; enable_log_file_validation = true",
    },
    CweComplianceMeta {
        cwe_id: "CWE-807",
        cwe_name: "Reliance on Untrusted Inputs in a Security Decision",
        owasp_top10: "A01:2021-Broken Access Control",
        cwe_top25_rank: None,
        fix_summary: "Never base RBAC or routing security decisions on spoofable HTTP headers (`X-Admin`, `X-Forwarded-For`).",
        fix_example: "authorize(ctx.verified_principal, Action::Delete)?;",
    },
    CweComplianceMeta {
        cwe_id: "CWE-840",
        cwe_name: "Business Logic Errors",
        owasp_top10: "A04:2021-Insecure Design",
        cwe_top25_rank: None,
        fix_summary: "Enforce atomic idempotency keys, monotonic balances, and server-side state machine invariants.",
        fix_example: "redeem_with_idempotency_key(tx, key, user_id)?;",
    },
    CweComplianceMeta {
        cwe_id: "CWE-922",
        cwe_name: "Insecure Storage of Sensitive Information ('Mobile AsyncStorage / Plaintext Cache')",
        owasp_top10: "A02:2021-Cryptographic Failures",
        cwe_top25_rank: None,
        fix_summary: "Store mobile tokens and keys in hardware-backed iOS Keychain (`WhenUnlockedThisDeviceOnly`) or Android Keystore.",
        fix_example: "await SecureStore.setItemAsync(\"auth_token\", token);",
    },
    // ── Wave-14: NIST PQC/CBOM, OWASP Agentic AI/MCP, PCI-DSS/GDPR/HIPAA/EU AI Act, Distributed Messaging/Resilience (152 CLI CWEs) ──
    CweComplianceMeta {
        cwe_id: "CWE-203",
        cwe_name: "Observable Discrepancy ('Account Enumeration / Oracle')",
        owasp_top10: "A01:2021-Broken Access Control",
        cwe_top25_rank: None,
        fix_summary: "Return uniform status codes, response shapes, and constant-time execution across valid and invalid identities.",
        fix_example: "return Err(AuthError::InvalidCredentials); // same message for unknown user & bad password",
    },
    CweComplianceMeta {
        cwe_id: "CWE-248",
        cwe_name: "Uncaught Exception",
        owasp_top10: "A04:2021-Insecure Design",
        cwe_top25_rank: None,
        fix_summary: "Handle errors explicitly with typed Results and fail-closed middleware without leaking stack traces.",
        fix_example: "let res = handler().map_err(ApiError::InternalSafe)?;",
    },
    CweComplianceMeta {
        cwe_id: "CWE-281",
        cwe_name: "Improper Preservation of Permissions",
        owasp_top10: "A01:2021-Broken Access Control",
        cwe_top25_rank: None,
        fix_summary: "Preserve least-privilege scopes across delegated sub-agents, file copies, and service handoffs.",
        fix_example: "spawn_subagent(scope=narrow_readonly_scope(parent_scope))",
    },
    CweComplianceMeta {
        cwe_id: "CWE-294",
        cwe_name: "Authentication Bypass by Capture-replay ('Event / Token Replay')",
        owasp_top10: "A07:2021-Identification and Authentication Failures",
        cwe_top25_rank: None,
        fix_summary: "Enforce bounded timestamp windows, nonces, and idempotent event deduplication stores on all consumers.",
        fix_example: "event_consumer.verify_nonce_and_window(&evt, Duration::from_secs(300))?;",
    },
    CweComplianceMeta {
        cwe_id: "CWE-313",
        cwe_name: "Cleartext Storage in a File or on Disk",
        owasp_top10: "A02:2021-Cryptographic Failures",
        cwe_top25_rank: None,
        fix_summary: "Encrypt sensitive records at rest with AES-256-GCM and KMS-managed data encryption keys.",
        fix_example: "aead_encrypt_aes256_gcm(&dek, &random_nonce, plaintext)",
    },
    CweComplianceMeta {
        cwe_id: "CWE-323",
        cwe_name: "Reusing a Nonce, Key Pair in Encryption ('AEAD Nonce Reuse')",
        owasp_top10: "A02:2021-Cryptographic Failures",
        cwe_top25_rank: None,
        fix_summary: "Generate a fresh 96-bit CSPRNG nonce (`os.urandom(12)` / `OsRng`) or strictly monotonic counter for every AEAD encryption.",
        fix_example: "nonce = os.urandom(12); ct = aesgcm.encrypt(nonce, data, aad)",
    },
    CweComplianceMeta {
        cwe_id: "CWE-331",
        cwe_name: "Insufficient Entropy",
        owasp_top10: "A02:2021-Cryptographic Failures",
        cwe_top25_rank: None,
        fix_summary: "Use >= 256 bits of OS CSPRNG entropy for keys, session tokens, and cryptographic salts.",
        fix_example: "let key: [u8; 32] = os_rng_bytes();",
    },
    CweComplianceMeta {
        cwe_id: "CWE-340",
        cwe_name: "Generation of Predictable Numbers or Identifiers",
        owasp_top10: "A02:2021-Cryptographic Failures",
        cwe_top25_rank: None,
        fix_summary: "Use UUIDv4 or CSPRNG tokens instead of sequential counters or timestamps for security-bearing IDs.",
        fix_example: "let token_id = Uuid::new_v4().to_string();",
    },
    CweComplianceMeta {
        cwe_id: "CWE-354",
        cwe_name: "Improper Validation of Integrity Check Value",
        owasp_top10: "A08:2021-Software and Data Integrity Failures",
        cwe_top25_rank: None,
        fix_summary: "Verify SHA-256 digests and detached signatures on every artifact, tool manifest, and SBOM before loading.",
        fix_example: "verify_sha256_digest(&artifact_bytes, &expected_digest)?;",
    },
    CweComplianceMeta {
        cwe_id: "CWE-359",
        cwe_name: "Exposure of Private Personal Information to an Unauthorized Actor ('GDPR / Consent')",
        owasp_top10: "A01:2021-Broken Access Control",
        cwe_top25_rank: None,
        fix_summary: "Require explicit user consent before enabling analytics/PII telemetry and honor Do-Not-Track controls.",
        fix_example: "analytics.init(consent_required=True, collect_pii=False)",
    },
    CweComplianceMeta {
        cwe_id: "CWE-385",
        cwe_name: "Covert Timing Channel",
        owasp_top10: "A02:2021-Cryptographic Failures",
        cwe_top25_rank: None,
        fix_summary: "Use constant-time comparison and blinded cryptographic operations on secret-dependent branches.",
        fix_example: "subtle::ConstantTimeEq::ct_eq(a, b)",
    },
    CweComplianceMeta {
        cwe_id: "CWE-404",
        cwe_name: "Improper Resource Shutdown or Release ('Missing Retention / TTL')",
        owasp_top10: "A04:2021-Insecure Design",
        cwe_top25_rank: None,
        fix_summary: "Configure explicit data retention TTLs and deterministic resource cleanup (`Drop`/context managers).",
        fix_example: "configure_store(retention_days=90)",
    },
    CweComplianceMeta {
        cwe_id: "CWE-425",
        cwe_name: "Direct Request ('Forced Browsing')",
        owasp_top10: "A01:2021-Broken Access Control",
        cwe_top25_rank: None,
        fix_summary: "Enforce server-side authorization on every route regardless of UI navigation state.",
        fix_example: "require_role(ctx, Role::Operator)?;",
    },
    CweComplianceMeta {
        cwe_id: "CWE-427",
        cwe_name: "Uncontrolled Search Path Element",
        owasp_top10: "A08:2021-Software and Data Integrity Failures",
        cwe_top25_rank: None,
        fix_summary: "Resolve executables and libraries via fixed absolute system paths rather than mutable PATH/LD_LIBRARY_PATH.",
        fix_example: "Command::new(\"/usr/bin/env\").env_clear()",
    },
    CweComplianceMeta {
        cwe_id: "CWE-444",
        cwe_name: "Inconsistent Interpretation of HTTP Requests ('Request Smuggling / Cache Poisoning')",
        owasp_top10: "A05:2021-Security Misconfiguration",
        cwe_top25_rank: None,
        fix_summary: "Honor Vary headers, include canonical Host in cache keys, and reject ambiguous Content-Length/Transfer-Encoding.",
        fix_example: "CacheLayer(ignore_vary=False, key_headers=[\"Host\", \"Accept-Encoding\"])",
    },
    CweComplianceMeta {
        cwe_id: "CWE-451",
        cwe_name: "User Interface Misrepresentation of Critical Information",
        owasp_top10: "A04:2021-Insecure Design",
        cwe_top25_rank: None,
        fix_summary: "Display exact verified target scope, authority boundary, and effect before human approval confirmation.",
        fix_example: "Render exact scope URI and dry-run diff in approval modal.",
    },
    CweComplianceMeta {
        cwe_id: "CWE-472",
        cwe_name: "External Control of Assumed-Immutable Web Parameter",
        owasp_top10: "A04:2021-Insecure Design",
        cwe_top25_rank: None,
        fix_summary: "Recompute authoritative prices, roles, and quotas server-side instead of trusting hidden form inputs.",
        fix_example: "let total = db.fetch_unit_price(sku)? * qty;",
    },
    CweComplianceMeta {
        cwe_id: "CWE-523",
        cwe_name: "Unprotected Transport of Credentials",
        owasp_top10: "A02:2021-Cryptographic Failures",
        cwe_top25_rank: None,
        fix_summary: "Enforce HTTPS/TLS 1.3 with HSTS on all credential submission and OAuth callback endpoints.",
        fix_example: "Strict-Transport-Security: max-age=63072000; includeSubDomains",
    },
    CweComplianceMeta {
        cwe_id: "CWE-636",
        cwe_name: "Not Failing Securely ('Failing Open')",
        owasp_top10: "A04:2021-Insecure Design",
        cwe_top25_rank: None,
        fix_summary: "Default all authentication, policy, and circuit-breaker checks to fail-closed (`fail_open=False`).",
        fix_example: "PolicyGate(fail_open=False)",
    },
    CweComplianceMeta {
        cwe_id: "CWE-674",
        cwe_name: "Uncontrolled Recursion ('Unbounded Autonomous Agent Loop')",
        owasp_top10: "A05:2021-Security Misconfiguration",
        cwe_top25_rank: None,
        fix_summary: "Bound every autonomous agent loop and parser recursion with strict finite `max_iterations` and deadline budgets.",
        fix_example: "AgentLoop(max_iterations=12, timeout_secs=60)",
    },
    CweComplianceMeta {
        cwe_id: "CWE-682",
        cwe_name: "Incorrect Calculation ('Floating-Point Currency Rounding')",
        owasp_top10: "A04:2021-Insecure Design",
        cwe_top25_rank: None,
        fix_summary: "Represent currency and ledger balances with exact fixed-point `Decimal` or integer minor units (cents).",
        fix_example: "payment_amount = Decimal(req.amount)",
    },
    CweComplianceMeta {
        cwe_id: "CWE-704",
        cwe_name: "Incorrect Type Conversion or Cast",
        owasp_top10: "A04:2021-Insecure Design",
        cwe_top25_rank: None,
        fix_summary: "Use checked fallible conversions (`TryFrom` / `try_into`) instead of lossy `as` casts on untrusted integers.",
        fix_example: "let count = usize::try_from(raw_len)?;",
    },
    CweComplianceMeta {
        cwe_id: "CWE-755",
        cwe_name: "Improper Handling of Exceptional Conditions ('Disabled Circuit Breaker / Fail-Open')",
        owasp_top10: "A04:2021-Insecure Design",
        cwe_top25_rank: None,
        fix_summary: "Keep circuit breakers active and propagate typed failure outcomes instead of failing open.",
        fix_example: "ServiceClient(circuit_breaker=True, fail_open=False)",
    },
    CweComplianceMeta {
        cwe_id: "CWE-908",
        cwe_name: "Use of Uninitialized Resource",
        owasp_top10: "A06:2021-Vulnerable and Outdated Components",
        cwe_top25_rank: None,
        fix_summary: "Initialize all buffers and structs safely before use; avoid uninitialized memory APIs.",
        fix_example: "let mut buf = vec![0u8; len];",
    },
    // ── Wave-15: Data/MLOps Pipelines, Embedded/IoT/OT (IEC-62443/MISRA-C), Smart-Contract/Ledger, Browser/WASM/Client (176 CLI CWEs) ──
    CweComplianceMeta {
        cwe_id: "CWE-121",
        cwe_name: "Stack-based Buffer Overflow",
        owasp_top10: "A06:2021-Vulnerable and Outdated Components",
        cwe_top25_rank: None,
        fix_summary: "Replace fixed-stack unbounded writes with bounds-checked `snprintf`/`strlcpy` or safe Rust slices.",
        fix_example: "snprintf(buf, sizeof(buf), \"%s\", input);",
    },
    CweComplianceMeta {
        cwe_id: "CWE-122",
        cwe_name: "Heap-based Buffer Overflow",
        owasp_top10: "A06:2021-Vulnerable and Outdated Components",
        cwe_top25_rank: None,
        fix_summary: "Validate allocation capacity before heap copies and prefer memory-safe containers (`Vec`, `String`).",
        fix_example: "let mut v = Vec::with_capacity(bounded_len);",
    },
    CweComplianceMeta {
        cwe_id: "CWE-126",
        cwe_name: "Buffer Over-read",
        owasp_top10: "A06:2021-Vulnerable and Outdated Components",
        cwe_top25_rank: None,
        fix_summary: "Bound all read loops and FFI slice lengths to verified buffer capacities.",
        fix_example: "let chunk = buf.get(..n).ok_or(Error::OutOfBounds)?;",
    },
    CweComplianceMeta {
        cwe_id: "CWE-127",
        cwe_name: "Buffer Under-read",
        owasp_top10: "A06:2021-Vulnerable and Outdated Components",
        cwe_top25_rank: None,
        fix_summary: "Verify non-negative offsets with unsigned checked arithmetic before indexing buffers.",
        fix_example: "let idx = base.checked_sub(off).ok_or(Error::Underflow)?;",
    },
    CweComplianceMeta {
        cwe_id: "CWE-131",
        cwe_name: "Incorrect Calculation of Buffer Size",
        owasp_top10: "A06:2021-Vulnerable and Outdated Components",
        cwe_top25_rank: None,
        fix_summary: "Include NUL terminators and element byte widths via `calloc(n, sizeof(T))` or checked math.",
        fix_example: "void *p = calloc(count, sizeof(entry_t));",
    },
    CweComplianceMeta {
        cwe_id: "CWE-170",
        cwe_name: "Improper Null Termination",
        owasp_top10: "A06:2021-Vulnerable and Outdated Components",
        cwe_top25_rank: None,
        fix_summary: "Explicitly NUL-terminate C strings after bounded copies and validate length before `CStr::from_ptr`.",
        fix_example: "buf[sizeof(buf) - 1] = '\\0';",
    },
    CweComplianceMeta {
        cwe_id: "CWE-193",
        cwe_name: "Off-by-one Error",
        owasp_top10: "A04:2021-Insecure Design",
        cwe_top25_rank: None,
        fix_summary: "Use half-open iterator ranges (`0..len`) instead of manual index arithmetic.",
        fix_example: "for item in slice.iter() { ... }",
    },
    CweComplianceMeta {
        cwe_id: "CWE-242",
        cwe_name: "Use of Inherently Dangerous Function ('gets / tmpnam')",
        owasp_top10: "A06:2021-Vulnerable and Outdated Components",
        cwe_top25_rank: None,
        fix_summary: "Eliminate banned C/POSIX functions (`gets`, `strcpy`, `sprintf`, `mktemp`) per CERT-C/MISRA-C.",
        fix_example: "fgets(buf, sizeof(buf), stdin);",
    },
    CweComplianceMeta {
        cwe_id: "CWE-256",
        cwe_name: "Plaintext Storage of a Password",
        owasp_top10: "A02:2021-Cryptographic Failures",
        cwe_top25_rank: None,
        fix_summary: "Hash passwords with Argon2id or bcrypt (>=12 rounds) and never store raw passwords in configs or DBs.",
        fix_example: "argon2.hash_password(pw, &salt)",
    },
    CweComplianceMeta {
        cwe_id: "CWE-273",
        cwe_name: "Improper Check for Dropped Privileges",
        owasp_top10: "A04:2021-Insecure Design",
        cwe_top25_rank: None,
        fix_summary: "Verify return codes of `setuid`/`setgid` privilege drops and fail closed on error.",
        fix_example: "if (setuid(non_root_uid) != 0) _exit(1);",
    },
    CweComplianceMeta {
        cwe_id: "CWE-286",
        cwe_name: "Incorrect User Management",
        owasp_top10: "A01:2021-Broken Access Control",
        cwe_top25_rank: None,
        fix_summary: "Assign least-privilege service accounts per workload and disable shared default admin accounts.",
        fix_example: "Disable admin_enabled and bind scoped Entra Managed Identity.",
    },
    CweComplianceMeta {
        cwe_id: "CWE-304",
        cwe_name: "Missing Critical Step in Authentication",
        owasp_top10: "A07:2021-Identification and Authentication Failures",
        cwe_top25_rank: None,
        fix_summary: "Complete every required MFA, signature, and session-binding step before granting authenticated state.",
        fix_example: "verify_mfa_and_signer(&session, &challenge)?;",
    },
    CweComplianceMeta {
        cwe_id: "CWE-314",
        cwe_name: "Cleartext Storage in the Registry",
        owasp_top10: "A02:2021-Cryptographic Failures",
        cwe_top25_rank: None,
        fix_summary: "Protect local secrets with OS-backed DPAPI/Keychain/Keystore rather than plaintext registry/config keys.",
        fix_example: "Use Windows DPAPI or OS Keychain for local secret storage.",
    },
    CweComplianceMeta {
        cwe_id: "CWE-322",
        cwe_name: "Key Exchange without Entity Authentication",
        owasp_top10: "A02:2021-Cryptographic Failures",
        cwe_top25_rank: None,
        fix_summary: "Authenticate both peers via TLS certificates or mTLS/BLE MITM-protected pairing during key exchange.",
        fix_example: "Enforce mutual TLS or authenticated BLE numeric comparison pairing.",
    },
    CweComplianceMeta {
        cwe_id: "CWE-367",
        cwe_name: "Time-of-check Time-of-use (TOCTOU) Race Condition",
        owasp_top10: "A04:2021-Insecure Design",
        cwe_top25_rank: None,
        fix_summary: "Operate on file descriptors (`openat`/`fstat`) and atomic DB transactions rather than path-level check-then-use.",
        fix_example: "OpenOptions::new().write(true).create_new(true).open(path)?",
    },
    CweComplianceMeta {
        cwe_id: "CWE-412",
        cwe_name: "Unrestricted Externally Accessible Lock",
        owasp_top10: "A04:2021-Insecure Design",
        cwe_top25_rank: None,
        fix_summary: "Scope advisory locks and mutex paths to private directories with restricted owner permissions.",
        fix_example: "Place lockfiles inside mode 0700 runtime state directory.",
    },
    CweComplianceMeta {
        cwe_id: "CWE-436",
        cwe_name: "Interpretation Conflict",
        owasp_top10: "A05:2021-Security Misconfiguration",
        cwe_top25_rank: None,
        fix_summary: "Normalize and parse headers, paths, and SQL/Jinja templates with a single canonical parser.",
        fix_example: "Reject duplicate Host/Content-Length headers at ingress.",
    },
    CweComplianceMeta {
        cwe_id: "CWE-457",
        cwe_name: "Use of Uninitialized Variable",
        owasp_top10: "A06:2021-Vulnerable and Outdated Components",
        cwe_top25_rank: None,
        fix_summary: "Initialize every stack and struct variable at declaration; enable `-Wuninitialized`.",
        fix_example: "int status = -1;",
    },
    CweComplianceMeta {
        cwe_id: "CWE-565",
        cwe_name: "Reliance on Cookies without Validation and Integrity Checking",
        owasp_top10: "A08:2021-Software and Data Integrity Failures",
        cwe_top25_rank: None,
        fix_summary: "Sign and verify all security-bearing cookies with HMAC-SHA256 or AEAD server keys.",
        fix_example: "let payload = verify_signed_cookie(&cookie_val, &key)?;",
    },
    CweComplianceMeta {
        cwe_id: "CWE-617",
        cwe_name: "Reachable Assertion ('Panic / DoS on Untrusted Input')",
        owasp_top10: "A04:2021-Insecure Design",
        cwe_top25_rank: None,
        fix_summary: "Replace `assert!`/`unwrap()`/`expect()` on untrusted input with fallible `Result` error returns.",
        fix_example: "let v = parse_input(raw).ok_or(Error::InvalidInput)?;",
    },
    CweComplianceMeta {
        cwe_id: "CWE-665",
        cwe_name: "Improper Initialization",
        owasp_top10: "A05:2021-Security Misconfiguration",
        cwe_top25_rank: None,
        fix_summary: "Initialize security contexts, TLS configs, and sandboxes fail-closed by default.",
        fix_example: "SecurityConfig::strict_default()",
    },
    CweComplianceMeta {
        cwe_id: "CWE-672",
        cwe_name: "Operation on a Resource after Expiration or Release",
        owasp_top10: "A06:2021-Vulnerable and Outdated Components",
        cwe_top25_rank: None,
        fix_summary: "Check token/session expiry and resource lifecycle state before every privileged operation.",
        fix_example: "ensure!(now < token.expires_at, AuthError::Expired);",
    },
    CweComplianceMeta {
        cwe_id: "CWE-841",
        cwe_name: "Improper Enforcement of Behavioral Workflow ('Reentrancy / CEI Violation')",
        owasp_top10: "A04:2021-Insecure Design",
        cwe_top25_rank: None,
        fix_summary: "Apply Checks-Effects-Interactions ordering and reentrancy mutex guards before external value transfers.",
        fix_example: "balances[msg.sender] = 0; // update state BEFORE external call with nonReentrant",
    },
    CweComplianceMeta {
        cwe_id: "CWE-1022",
        cwe_name: "Use of Web Link to Untrusted Target with window.opener Access ('Reverse Tabnabbing')",
        owasp_top10: "A05:2021-Security Misconfiguration",
        cwe_top25_rank: None,
        fix_summary: "Always pass `noopener,noreferrer` on `window.open(..., '_blank')` and external `target=\"_blank\"` links.",
        fix_example: "window.open(url, \"_blank\", \"noopener,noreferrer\")",
    },
    // ── Wave-16: Enterprise IAM/Federation, Observability/SIEM/Audit, Runtime/Kernel/eBPF, OPA/Vault/Database (200 CLI CWEs!) ──
    CweComplianceMeta {
        cwe_id: "CWE-114",
        cwe_name: "Process Control ('Untrusted Dynamic Library Load')",
        owasp_top10: "A08:2021-Software and Data Integrity Failures",
        cwe_top25_rank: None,
        fix_summary: "Load shared libraries exclusively from verified absolute system paths without untrusted LD_PRELOAD.",
        fix_example: "dlopen(\"/usr/lib/x86_64-linux-gnu/libtrusted.so\", RTLD_NOW)",
    },
    CweComplianceMeta {
        cwe_id: "CWE-123",
        cwe_name: "Write-what-where Condition",
        owasp_top10: "A06:2021-Vulnerable and Outdated Components",
        cwe_top25_rank: None,
        fix_summary: "Disallow raw arbitrary pointer writes (`bpf_probe_write_user`, unchecked pointer offsets) on untrusted addresses.",
        fix_example: "Write only to verifier-checked bounded map entries.",
    },
    CweComplianceMeta {
        cwe_id: "CWE-124",
        cwe_name: "Buffer Underwrite ('Buffer Underflow')",
        owasp_top10: "A06:2021-Vulnerable and Outdated Components",
        cwe_top25_rank: None,
        fix_summary: "Validate array indices are non-negative and within slice bounds before mutation.",
        fix_example: "if let Some(slot) = buf.get_mut(idx) { *slot = val; }",
    },
    CweComplianceMeta {
        cwe_id: "CWE-138",
        cwe_name: "Improper Neutralization of Special Elements",
        owasp_top10: "A03:2021-Injection",
        cwe_top25_rank: None,
        fix_summary: "Escape or parameterize protocol delimiters across LDAP, SIEM CEF, and SQL boundaries.",
        fix_example: "escape_cef_field(&header_val)",
    },
    CweComplianceMeta {
        cwe_id: "CWE-178",
        cwe_name: "Improper Handling of Case Sensitivity",
        owasp_top10: "A01:2021-Broken Access Control",
        cwe_top25_rank: None,
        fix_summary: "Normalize routes, hosts, and RBAC principals with ASCII case-folding before allowlist checks.",
        fix_example: "allowed_hosts.contains(&host.to_ascii_lowercase())",
    },
    CweComplianceMeta {
        cwe_id: "CWE-194",
        cwe_name: "Unexpected Sign Extension",
        owasp_top10: "A04:2021-Insecure Design",
        cwe_top25_rank: None,
        fix_summary: "Convert signed lengths with fallible `usize::try_from` instead of implicit sign-extending casts.",
        fix_example: "let n = usize::try_from(signed_len)?;",
    },
    CweComplianceMeta {
        cwe_id: "CWE-195",
        cwe_name: "Signed to Unsigned Conversion Error",
        owasp_top10: "A04:2021-Insecure Design",
        cwe_top25_rank: None,
        fix_summary: "Reject negative lengths explicitly before passing values to unsigned allocation/copy APIs.",
        fix_example: "if len < 0 { return Err(Error::NegativeLength); }",
    },
    CweComplianceMeta {
        cwe_id: "CWE-241",
        cwe_name: "Improper Handling of Unexpected Data Type",
        owasp_top10: "A03:2021-Injection",
        cwe_top25_rank: None,
        fix_summary: "Enforce strict schema typing on JSON/SCIM/OIDC payloads rather than dynamic coercion.",
        fix_example: "serde_json::from_slice::<StrictPayload>(body)?",
    },
    CweComplianceMeta {
        cwe_id: "CWE-255",
        cwe_name: "Credentials Management Errors",
        owasp_top10: "A07:2021-Identification and Authentication Failures",
        cwe_top25_rank: None,
        fix_summary: "Issue short-lived Workload Identity / OIDC federated tokens with automatic revocation instead of static secrets.",
        fix_example: "VaultClient(auto_revoke=True, ttl_secs=900)",
    },
    CweComplianceMeta {
        cwe_id: "CWE-266",
        cwe_name: "Incorrect Privilege Assignment",
        owasp_top10: "A01:2021-Broken Access Control",
        cwe_top25_rank: None,
        fix_summary: "Grant minimal scoped Entra/IAM permissions and disable public-client flows for privileged apps.",
        fix_example: "allow_public_client = false",
    },
    CweComplianceMeta {
        cwe_id: "CWE-272",
        cwe_name: "Least Privilege Violation",
        owasp_top10: "A04:2021-Insecure Design",
        cwe_top25_rank: None,
        fix_summary: "Drop all unnecessary Linux capabilities and run under non-root UID with Seccomp/AppArmor profiles.",
        fix_example: "docker run --cap-drop=ALL --security-opt=no-new-privileges",
    },
    CweComplianceMeta {
        cwe_id: "CWE-280",
        cwe_name: "Improper Handling of Insufficient Permissions or Privileges",
        owasp_top10: "A01:2021-Broken Access Control",
        cwe_top25_rank: None,
        fix_summary: "Abort immediately on failed privilege drops or denied authorization checks without falling through.",
        fix_example: "drop_privileges(uid)?;",
    },
    CweComplianceMeta {
        cwe_id: "CWE-299",
        cwe_name: "Improper Check for Certificate Revocation",
        owasp_top10: "A07:2021-Identification and Authentication Failures",
        cwe_top25_rank: None,
        fix_summary: "Validate CRL/OCSP stapling or short-lived mTLS certificates in enterprise service meshes.",
        fix_example: "Enable OCSP stapling and 24h SPIFFE mTLS cert rotation.",
    },
    CweComplianceMeta {
        cwe_id: "CWE-305",
        cwe_name: "Authentication Bypass by Primary Weakness",
        owasp_top10: "A07:2021-Identification and Authentication Failures",
        cwe_top25_rank: None,
        fix_summary: "Require WebAuthn `userVerification: 'required'` and strict OIDC `aud`/`iss`/`nonce` validation.",
        fix_example: "oidc.decode_id_token(tok, verify_aud=True, verify_iss=True, verify_nonce=True)",
    },
    CweComplianceMeta {
        cwe_id: "CWE-325",
        cwe_name: "Missing Cryptographic Step",
        owasp_top10: "A02:2021-Cryptographic Failures",
        cwe_top25_rank: None,
        fix_summary: "Complete full signature, hash-chain, and AEAD authentication tag checks before trusting decrypted payloads.",
        fix_example: "audit.replay(verify_audit_chain=True)",
    },
    CweComplianceMeta {
        cwe_id: "CWE-335",
        cwe_name: "Incorrect Usage of Seeds in Pseudo-Random Number Generator",
        owasp_top10: "A02:2021-Cryptographic Failures",
        cwe_top25_rank: None,
        fix_summary: "Draw cryptographic keys and session IDs directly from OS CSPRNG without manual re-seeding.",
        fix_example: "OsRng.fill_bytes(&mut key_buf)",
    },
    CweComplianceMeta {
        cwe_id: "CWE-348",
        cwe_name: "Use of Less Trusted Source",
        owasp_top10: "A01:2021-Broken Access Control",
        cwe_top25_rank: None,
        fix_summary: "Derive client IP and identity from verified mTLS peer certificates rather than spoofable X-Forwarded-For headers.",
        fix_example: "let peer_id = tls_conn.verified_spiffe_id()?;",
    },
    CweComplianceMeta {
        cwe_id: "CWE-353",
        cwe_name: "Missing Support for Integrity Check",
        owasp_top10: "A08:2021-Software and Data Integrity Failures",
        cwe_top25_rank: None,
        fix_summary: "Sign telemetry/audit receipts and verify Merkle/hash-chain integrity end-to-end.",
        fix_example: "verify_merkle_proof(&receipt, &root_hash)?;",
    },
    CweComplianceMeta {
        cwe_id: "CWE-390",
        cwe_name: "Detection of Error Condition Without Action",
        owasp_top10: "A09:2021-Security Logging and Monitoring Failures",
        cwe_top25_rank: None,
        fix_summary: "Emit structured security alerts and fail closed whenever an authentication or integrity check errors.",
        fix_example: "if let Err(e) = verify(&req) { emit_audit_denial(&e); return Err(e); }",
    },
    CweComplianceMeta {
        cwe_id: "CWE-396",
        cwe_name: "Declaration of Catch for Generic Exception",
        owasp_top10: "A04:2021-Insecure Design",
        cwe_top25_rank: None,
        fix_summary: "Handle specific error variants explicitly so security denials are never swallowed by catch-all handlers.",
        fix_example: "match auth_result { Ok(p) => p, Err(AuthErr::Denied) => return StatusCode::FORBIDDEN }",
    },
    CweComplianceMeta {
        cwe_id: "CWE-407",
        cwe_name: "Inefficient Algorithmic Complexity",
        owasp_top10: "A05:2021-Security Misconfiguration",
        cwe_top25_rank: None,
        fix_summary: "Use linear-time regex engines, bounded graph depths, and $O(1)$ index lookups on untrusted input.",
        fix_example: "Enforce max_depth=8 and linear-time DFA regex.",
    },
    CweComplianceMeta {
        cwe_id: "CWE-428",
        cwe_name: "Unquoted Search Path or Element",
        owasp_top10: "A08:2021-Software and Data Integrity Failures",
        cwe_top25_rank: None,
        fix_summary: "Quote absolute executable paths and pass explicit argv arrays without shell word splitting.",
        fix_example: "Command::new(\"/usr/local/bin/worker\").arg(&safe_flag)",
    },
    CweComplianceMeta {
        cwe_id: "CWE-539",
        cwe_name: "Use of Persistent Cookies Containing Sensitive Information",
        owasp_top10: "A02:2021-Cryptographic Failures",
        cwe_top25_rank: None,
        fix_summary: "Keep session cookies short-lived, opaque, `HttpOnly`, `Secure`, and `SameSite=Strict`.",
        fix_example: "Set-Cookie: sid=<opaque>; HttpOnly; Secure; SameSite=Strict; Max-Age=3600",
    },
    CweComplianceMeta {
        cwe_id: "CWE-706",
        cwe_name: "Use of Incorrectly-Resolved Name or Reference",
        owasp_top10: "A01:2021-Broken Access Control",
        cwe_top25_rank: None,
        fix_summary: "Canonicalize symlinks and namespace references before enforcing policy or mount restrictions.",
        fix_example: "let canon = fs::canonicalize(target)?; ensure!(canon.starts_with(&root));",
    },
    // ── Wave-17: MITRE ATT&CK v16 / CVSS4, Artifact Provenance/Signing, Network Gateway/Ingress, FinOps & 7-Safeguards (224 CLI CWEs) ──
    CweComplianceMeta {
        cwe_id: "CWE-118",
        cwe_name: "Incorrect Access of Indexable Resource ('Range Error')",
        owasp_top10: "A06:2021-Vulnerable and Outdated Components",
        cwe_top25_rank: None,
        fix_summary: "Validate collection bounds with checked `.get()` accessors across every untrusted index.",
        fix_example: "let item = items.get(idx).ok_or(Error::OutOfRange)?;",
    },
    CweComplianceMeta {
        cwe_id: "CWE-135",
        cwe_name: "Incorrect Calculation of Multi-Byte String Length",
        owasp_top10: "A06:2021-Vulnerable and Outdated Components",
        cwe_top25_rank: None,
        fix_summary: "Use UTF-8 char-boundary-aware APIs (`str::get`, `is_char_boundary`) instead of raw byte slicing.",
        fix_example: "let prefix: String = s.chars().take(64).collect();",
    },
    CweComplianceMeta {
        cwe_id: "CWE-176",
        cwe_name: "Improper Handling of Unicode Encoding",
        owasp_top10: "A03:2021-Injection",
        cwe_top25_rank: None,
        fix_summary: "Normalize Unicode strings (NFC) before applying security filters and identifier checks.",
        fix_example: "normalize_and_validate_ascii_ident(raw)?;",
    },
    CweComplianceMeta {
        cwe_id: "CWE-180",
        cwe_name: "Incorrect Behavior Order: Validate Before Canonicalize",
        owasp_top10: "A01:2021-Broken Access Control",
        cwe_top25_rank: None,
        fix_summary: "Always canonicalize paths, URLs, and host headers BEFORE running allowlist validation.",
        fix_example: "let norm = canonicalize(input)?; verify_allowed(&norm)?;",
    },
    CweComplianceMeta {
        cwe_id: "CWE-196",
        cwe_name: "Unsigned to Signed Conversion Error",
        owasp_top10: "A04:2021-Insecure Design",
        cwe_top25_rank: None,
        fix_summary: "Convert unsigned sizes with `i64::try_from` rather than wrapping `as i64` casts.",
        fix_example: "let signed = i64::try_from(unsigned_val)?;",
    },
    CweComplianceMeta {
        cwe_id: "CWE-197",
        cwe_name: "Numeric Truncation Error",
        owasp_top10: "A04:2021-Insecure Design",
        cwe_top25_rank: None,
        fix_summary: "Use fallible `u32::try_from` / `u16::try_from` when narrowing integer widths.",
        fix_example: "let port = u16::try_from(raw_port)?;",
    },
    CweComplianceMeta {
        cwe_id: "CWE-201",
        cwe_name: "Insertion of Sensitive Information Into Sent Data",
        owasp_top10: "A01:2021-Broken Access Control",
        cwe_top25_rank: None,
        fix_summary: "Scrub internal credentials, tokens, and host metadata from outbound webhooks and telemetry.",
        fix_example: "payload.redact_sensitive_fields();",
    },
    CweComplianceMeta {
        cwe_id: "CWE-212",
        cwe_name: "Improper Removal of Sensitive Information Before Storage or Transfer",
        owasp_top10: "A02:2021-Cryptographic Failures",
        cwe_top25_rank: None,
        fix_summary: "Zeroize or strip secret fields before persisting snapshots, backups, or cross-service payloads.",
        fix_example: "zeroize_secret(&mut key_bytes);",
    },
    CweComplianceMeta {
        cwe_id: "CWE-226",
        cwe_name: "Sensitive Information in Resource Not Removed Before Reuse",
        owasp_top10: "A02:2021-Cryptographic Failures",
        cwe_top25_rank: None,
        fix_summary: "Clear temporary buffers and ephemeral tenant workspaces before pooling or reusing runners.",
        fix_example: "ephemeral_dir.wipe_and_remove()?;",
    },
    CweComplianceMeta {
        cwe_id: "CWE-244",
        cwe_name: "Improper Clearing of Heap Memory Before Release ('Heap Inspection')",
        owasp_top10: "A02:2021-Cryptographic Failures",
        cwe_top25_rank: None,
        fix_summary: "Overwrite cryptographic key material in memory before freeing heap allocations.",
        fix_example: "Use ZeroizeOnDrop for in-memory secret buffers.",
    },
    CweComplianceMeta {
        cwe_id: "CWE-264",
        cwe_name: "Permissions, Privileges, and Access Controls",
        owasp_top10: "A01:2021-Broken Access Control",
        cwe_top25_rank: None,
        fix_summary: "Enforce explicit least-privilege RBAC and human approval separation across all control-plane actions.",
        fix_example: "require_distinct_approver_and_executor(&req)?;",
    },
    CweComplianceMeta {
        cwe_id: "CWE-291",
        cwe_name: "Reliance on IP Address for Authentication",
        owasp_top10: "A07:2021-Identification and Authentication Failures",
        cwe_top25_rank: None,
        fix_summary: "Authenticate service peers using cryptographic mTLS or signed workload identity tokens rather than source IP.",
        fix_example: "verify_mtls_client_cert(&peer)?;",
    },
    CweComplianceMeta {
        cwe_id: "CWE-310",
        cwe_name: "Cryptographic Issues",
        owasp_top10: "A02:2021-Cryptographic Failures",
        cwe_top25_rank: None,
        fix_summary: "Use modern AEAD ciphers (AES-256-GCM), TLS 1.3, and NIST FIPS 203/204 PQC migration plans.",
        fix_example: "Use TLS 1.3 + X25519MLKEM768 + AES-256-GCM.",
    },
    CweComplianceMeta {
        cwe_id: "CWE-336",
        cwe_name: "Same Seed in Pseudo-Random Number Generator (PRNG)",
        owasp_top10: "A02:2021-Cryptographic Failures",
        cwe_top25_rank: None,
        fix_summary: "Never reuse a fixed PRNG seed for nonces, session tokens, or cryptographic challenges.",
        fix_example: "let nonce = csprng_bytes::<12>();",
    },
    CweComplianceMeta {
        cwe_id: "CWE-350",
        cwe_name: "Reliance on Reverse DNS Resolution / Unchecked Host Header",
        owasp_top10: "A05:2021-Security Misconfiguration",
        cwe_top25_rank: None,
        fix_summary: "Bind an explicit `ALLOWED_HOSTS` allowlist and never rely on reverse DNS or wildcard Host headers.",
        fix_example: "ALLOWED_HOSTS = [\"console.example.com\"]",
    },
    CweComplianceMeta {
        cwe_id: "CWE-358",
        cwe_name: "Improperly Implemented Security Check for Standard",
        owasp_top10: "A07:2021-Identification and Authentication Failures",
        cwe_top25_rank: None,
        fix_summary: "Follow complete RFC/OIDC/Cosign verification sequences including Rekor transparency log checks.",
        fix_example: "cosign verify --certificate-identity=... --certificate-oidc-issuer=... image@sha256:...",
    },
    CweComplianceMeta {
        cwe_id: "CWE-378",
        cwe_name: "Creation of Temporary File With Insecure Permissions",
        owasp_top10: "A01:2021-Broken Access Control",
        cwe_top25_rank: None,
        fix_summary: "Create temporary files with restrictive `0600` owner-only permissions in private directories.",
        fix_example: "OpenOptions::new().mode(0o600).create_new(true).open(path)?",
    },
    CweComplianceMeta {
        cwe_id: "CWE-419",
        cwe_name: "Unprotected Primary Channel",
        owasp_top10: "A01:2021-Broken Access Control",
        cwe_top25_rank: None,
        fix_summary: "Bind admin and Envoy/Traefik control planes strictly to loopback with authenticated mTLS.",
        fix_example: "admin.address = 127.0.0.1:9901  # never 0.0.0.0",
    },
    CweComplianceMeta {
        cwe_id: "CWE-430",
        cwe_name: "Deployment of Wrong Handler",
        owasp_top10: "A05:2021-Security Misconfiguration",
        cwe_top25_rank: None,
        fix_summary: "Register explicit typed route handlers and reject ambiguous proxy path normalization.",
        fix_example: "merge_slashes on; ignore_invalid_headers on;",
    },
    CweComplianceMeta {
        cwe_id: "CWE-470",
        cwe_name: "Use of Externally-Controlled Input to Select Classes or Code ('Unsafe Reflection')",
        owasp_top10: "A03:2021-Injection",
        cwe_top25_rank: None,
        fix_summary: "Dispatch plugin/class selection through a static compile-time allowlist map rather than dynamic reflection.",
        fix_example: "let handler = REGISTERED_HANDLERS.get(name).ok_or(Error::Unknown)?;",
    },
    CweComplianceMeta {
        cwe_id: "CWE-497",
        cwe_name: "Exposure of Sensitive System Information to an Unauthorized Control Sphere",
        owasp_top10: "A05:2021-Security Misconfiguration",
        cwe_top25_rank: None,
        fix_summary: "Suppress internal hostnames, banner versions, and stack traces in external HTTP/DNS responses.",
        fix_example: "server_tokens off; allow-transfer { none; };",
    },
    CweComplianceMeta {
        cwe_id: "CWE-525",
        cwe_name: "Use of Web Browser Cache Containing Sensitive Information",
        owasp_top10: "A05:2021-Security Misconfiguration",
        cwe_top25_rank: None,
        fix_summary: "Send `Cache-Control: no-store` on all sensitive console API and authentication responses.",
        fix_example: "Cache-Control: no-store",
    },
    CweComplianceMeta {
        cwe_id: "CWE-540",
        cwe_name: "Inclusion of Sensitive Information in Source Code",
        owasp_top10: "A05:2021-Security Misconfiguration",
        cwe_top25_rank: None,
        fix_summary: "Keep signing keys, private certificates, and customer identifiers strictly outside Git repositories.",
        fix_example: "Load signing keys from KMS/HSM at release time only.",
    },
    CweComplianceMeta {
        cwe_id: "CWE-620",
        cwe_name: "Unverified Password Change",
        owasp_top10: "A07:2021-Identification and Authentication Failures",
        cwe_top25_rank: None,
        fix_summary: "Require current credential and step-up MFA verification before password or passkey changes.",
        fix_example: "verify_current_auth_and_mfa(&user, &step_up)?;",
    },
    CweComplianceMeta {
        cwe_id: "CWE-185",
        cwe_name: "Incorrect Regular Expression",
        owasp_top10: "A03:2021-Injection",
        cwe_top25_rank: None,
        fix_summary: "Anchor validation regexes with ^ and $ and avoid ambiguous nested quantifiers.",
        fix_example: "Regex::new(r\"^[a-z0-9-]{3,63}$\")",
    },
    CweComplianceMeta {
        cwe_id: "CWE-187",
        cwe_name: "Partial String Comparison",
        owasp_top10: "A07:2021-Identification and Authentication Failures",
        cwe_top25_rank: None,
        fix_summary: "Compare full normalized identifiers and constant-time MAC digests instead of prefix checks.",
        fix_example: "subtle::ConstantTimeEq::ct_eq(a, b)",
    },
    CweComplianceMeta {
        cwe_id: "CWE-243",
        cwe_name: "Creation of chroot Jail Without Changing Working Directory",
        owasp_top10: "A05:2021-Security Misconfiguration",
        cwe_top25_rank: None,
        fix_summary: "Always chdir('/') and drop root privileges immediately after chroot or prefer pivot_root/namespaces.",
        fix_example: "chroot(dir)?; chdir(\"/\")?; setuid(nobody)?;",
    },
    CweComplianceMeta {
        cwe_id: "CWE-253",
        cwe_name: "Incorrect Check of Function Return Value",
        owasp_top10: "A05:2021-Security Misconfiguration",
        cwe_top25_rank: None,
        fix_summary: "Handle every Result/error return from security-sensitive syscalls and crypto verifiers explicitly.",
        fix_example: "verify_signature(&payload, &sig)?;",
    },
    CweComplianceMeta {
        cwe_id: "CWE-267",
        cwe_name: "Privilege Defined With Unsafe Actions",
        owasp_top10: "A01:2021-Broken Access Control",
        cwe_top25_rank: None,
        fix_summary: "Restrict privileged roles to narrowly scoped least-privilege actions with explicit approval gates.",
        fix_example: "role.allow_only(&[\"read:metrics\"])",
    },
    CweComplianceMeta {
        cwe_id: "CWE-268",
        cwe_name: "Privilege Chaining",
        owasp_top10: "A01:2021-Broken Access Control",
        cwe_top25_rank: None,
        fix_summary: "Prevent transitive privilege escalation across delegated tokens, runners, and service accounts.",
        fix_example: "token.scope_down(exact_audience, exact_subject)",
    },
    CweComplianceMeta {
        cwe_id: "CWE-274",
        cwe_name: "Improper Handling of Insufficient Privileges",
        owasp_top10: "A01:2021-Broken Access Control",
        cwe_top25_rank: None,
        fix_summary: "Fail closed whenever an authorization or RBAC check cannot verify sufficient privileges.",
        fix_example: "if !authz.has_permission(actor, action) { return Err(Denied); }",
    },
    CweComplianceMeta {
        cwe_id: "CWE-277",
        cwe_name: "Insecure Inherited Permissions",
        owasp_top10: "A05:2021-Security Misconfiguration",
        cwe_top25_rank: None,
        fix_summary: "Set restrictive umask (0o077) and explicit file/directory modes when creating artifacts.",
        fix_example: "OpenOptions::new().mode(0o600)",
    },
    CweComplianceMeta {
        cwe_id: "CWE-282",
        cwe_name: "Improper Ownership Management",
        owasp_top10: "A01:2021-Broken Access Control",
        cwe_top25_rank: None,
        fix_summary: "Bind every multi-tenant record and storage object to an immutable verified tenant_id owner.",
        fix_example: "WHERE tenant_id = $1 AND resource_id = $2",
    },
    CweComplianceMeta {
        cwe_id: "CWE-283",
        cwe_name: "Unverified Ownership",
        owasp_top10: "A01:2021-Broken Access Control",
        cwe_top25_rank: None,
        fix_summary: "Verify resource ownership against the authenticated principal on every read, write, and export.",
        fix_example: "ensure_owner(&verified_claims, &resource)?;",
    },
    CweComplianceMeta {
        cwe_id: "CWE-364",
        cwe_name: "Signal Handler Race Condition",
        owasp_top10: "A04:2021-Insecure Design",
        cwe_top25_rank: None,
        fix_summary: "Use atomic flags or self-pipe/signalfd instead of shared mutable state in signal handlers.",
        fix_example: "SHUTDOWN_FLAG.store(true, Ordering::Release);",
    },
    CweComplianceMeta {
        cwe_id: "CWE-366",
        cwe_name: "Race Condition within a Thread",
        owasp_top10: "A04:2021-Insecure Design",
        cwe_top25_rank: None,
        fix_summary: "Protect shared state across tasks/goroutines with Mutex, RwLock, or message passing.",
        fix_example: "let mut map = shared_map.lock();",
    },
    CweComplianceMeta {
        cwe_id: "CWE-391",
        cwe_name: "Unchecked Error Condition",
        owasp_top10: "A05:2021-Security Misconfiguration",
        cwe_top25_rank: None,
        fix_summary: "Propagate or log-and-fail on unexpected errors rather than silently continuing in a degraded state.",
        fix_example: "let verified = check_policy(req)?;",
    },
    CweComplianceMeta {
        cwe_id: "CWE-401",
        cwe_name: "Missing Release of Memory after Effective Lifetime",
        owasp_top10: "A04:2021-Insecure Design",
        cwe_top25_rank: None,
        fix_summary: "Use RAII ownership, bounded caches, and explicit cleanup to prevent unbounded memory leaks.",
        fix_example: "LruCache::new(NonZeroUsize::new(1024))",
    },
    CweComplianceMeta {
        cwe_id: "CWE-459",
        cwe_name: "Incomplete Cleanup",
        owasp_top10: "A05:2021-Security Misconfiguration",
        cwe_top25_rank: None,
        fix_summary: "Reset pooled DB RLS session state, temp files, and credentials deterministically via RAII guards.",
        fix_example: "RESET app.current_tenant_id; DISCARD ALL;",
    },
    CweComplianceMeta {
        cwe_id: "CWE-460",
        cwe_name: "Improper Cleanup on Thrown Exception",
        owasp_top10: "A05:2021-Security Misconfiguration",
        cwe_top25_rank: None,
        fix_summary: "Release locks, transactions, and tenant contexts inside finally/Drop guards on error paths.",
        fix_example: "try { run_tx() } finally { reset_tenant_ctx() }",
    },
    CweComplianceMeta {
        cwe_id: "CWE-467",
        cwe_name: "Use of sizeof() on a Pointer Type",
        owasp_top10: "A04:2021-Insecure Design",
        cwe_top25_rank: None,
        fix_summary: "Compute allocation/copy sizes from the pointed-to element type or use safe typed slices.",
        fix_example: "calloc(count, sizeof(*ptr))",
    },
    CweComplianceMeta {
        cwe_id: "CWE-468",
        cwe_name: "Incorrect Pointer Scaling",
        owasp_top10: "A04:2021-Insecure Design",
        cwe_top25_rank: None,
        fix_summary: "Avoid manual byte-offset pointer arithmetic; use bounds-checked slice indexing.",
        fix_example: "slice.get(index)",
    },
    CweComplianceMeta {
        cwe_id: "CWE-479",
        cwe_name: "Signal Handler Use of a Non-reentrant Function",
        owasp_top10: "A04:2021-Insecure Design",
        cwe_top25_rank: None,
        fix_summary: "Invoke only async-signal-safe primitives inside POSIX signal handlers.",
        fix_example: "write(wakeup_fd, &[1u8])",
    },
    CweComplianceMeta {
        cwe_id: "CWE-480",
        cwe_name: "Use of Incorrect Operator",
        owasp_top10: "A04:2021-Insecure Design",
        cwe_top25_rank: None,
        fix_summary: "Avoid bitwise/assignment confusion in security guards and enable compiler lints.",
        fix_example: "if is_admin && is_verified { ... }",
    },
    CweComplianceMeta {
        cwe_id: "CWE-543",
        cwe_name: "Use of Singleton Pattern Without Synchronization in a Multithreaded Context",
        owasp_top10: "A04:2021-Insecure Design",
        cwe_top25_rank: None,
        fix_summary: "Initialize shared singletons using std::sync::OnceLock or thread-safe lazy initialization.",
        fix_example: "static CLIENT: OnceLock<Client> = OnceLock::new();",
    },
    CweComplianceMeta {
        cwe_id: "CWE-562",
        cwe_name: "Return of Stack Variable Address",
        owasp_top10: "A04:2021-Insecure Design",
        cwe_top25_rank: None,
        fix_summary: "Never return pointers or FFI handles to stack-allocated buffers; return owned heap allocations.",
        fix_example: "return owned Vec<u8> or Box<[u8]>",
    },
    CweComplianceMeta {
        cwe_id: "CWE-567",
        cwe_name: "Unsynchronized Access to Shared Data in a Multithreaded Context",
        owasp_top10: "A04:2021-Insecure Design",
        cwe_top25_rank: None,
        fix_summary: "Synchronize shared mutable collections across threads/goroutines with locks or concurrent maps.",
        fix_example: "Arc<RwLock<HashMap<K, V>>>",
    },
    CweComplianceMeta {
        cwe_id: "CWE-609",
        cwe_name: "Double-Checked Locking",
        owasp_top10: "A04:2021-Insecure Design",
        cwe_top25_rank: None,
        fix_summary: "Replace broken double-checked locking with OnceLock, sync.Once, or volatile/acquire-release semantics.",
        fix_example: "OnceLock::get_or_init(|| init())",
    },
    CweComplianceMeta {
        cwe_id: "CWE-61",
        cwe_name: "UNIX Symbolic Link (Symlink) Following",
        owasp_top10: "A01:2021-Broken Access Control",
        cwe_top25_rank: None,
        fix_summary: "Reject symbolic links via symlink_metadata and O_NOFOLLOW before reading or writing workspace paths.",
        fix_example: "if fs::symlink_metadata(p)?.file_type().is_symlink() { return Err(Denied); }",
    },
    CweComplianceMeta {
        cwe_id: "CWE-75",
        cwe_name: "Failure to Sanitize Special Elements into a Different Plane",
        owasp_top10: "A03:2021-Injection",
        cwe_top25_rank: None,
        fix_summary: "Apply context-specific encoding and structural parameterization at every protocol boundary.",
        fix_example: "encode_for_target_plane(input, TargetContext::Header)",
    },
    CweComplianceMeta {
        cwe_id: "CWE-80",
        cwe_name: "Improper Neutralization of Script-Related HTML Tags in a Web Page",
        owasp_top10: "A03:2021-Injection",
        cwe_top25_rank: None,
        fix_summary: "Use textContent or safe DOM builders instead of interpolating raw strings into HTML.",
        fix_example: "el.textContent = untrustedValue;",
    },
    CweComplianceMeta {
        cwe_id: "CWE-88",
        cwe_name: "Improper Neutralization of Argument Delimiters in a Command",
        owasp_top10: "A03:2021-Injection",
        cwe_top25_rank: None,
        fix_summary: "Insert `--` option terminators before untrusted positional arguments in CLI subprocess calls.",
        fix_example: "Command::new(\"git\").args([\"diff\", \"--\", user_path])",
    },
    CweComplianceMeta {
        cwe_id: "CWE-93",
        cwe_name: "Improper Neutralization of CRLF Sequences",
        owasp_top10: "A03:2021-Injection",
        cwe_top25_rank: None,
        fix_summary: "Strip or reject CR/LF characters before writing values into HTTP headers, SMTP, or audit logs.",
        fix_example: "if val.contains(['\\r', '\\n']) { return Err(InvalidHeader); }",
    },
    CweComplianceMeta {
        cwe_id: "CWE-98",
        cwe_name: "Improper Control of Filename for Include/Require Statement",
        owasp_top10: "A03:2021-Injection",
        cwe_top25_rank: None,
        fix_summary: "Resolve module or template includes strictly against a static compile-time allowlist.",
        fix_example: "match name { \"home\" => include_home(), _ => Err(NotFound) }",
    },
    CweComplianceMeta {
        cwe_id: "CWE-115",
        cwe_name: "Misinterpretation of Input",
        owasp_top10: "A04:2021-Insecure Design",
        cwe_top25_rank: None,
        fix_summary: "Use a single canonical parser across security filters and downstream protocol handlers.",
        fix_example: "let parsed = CanonicalUri::parse(raw)?;",
    },
    CweComplianceMeta {
        cwe_id: "CWE-183",
        cwe_name: "Permissive List of Allowed Inputs",
        owasp_top10: "A04:2021-Insecure Design",
        cwe_top25_rank: None,
        fix_summary: "Tighten allowlists to exact domain, command, and schema values rather than broad wildcards.",
        fix_example: "const ALLOWED_CMDS: &[&str] = &[\"status\", \"diff\"];",
    },
    CweComplianceMeta {
        cwe_id: "CWE-184",
        cwe_name: "Incomplete List of Disallowed Inputs",
        owasp_top10: "A04:2021-Insecure Design",
        cwe_top25_rank: None,
        fix_summary: "Replace denylist filtering with strict positive allowlist validation.",
        fix_example: "ensure_in_allowlist(input, &ALLOWED_SCHEMES)?;",
    },
    CweComplianceMeta {
        cwe_id: "CWE-204",
        cwe_name: "Observable Response Discrepancy",
        owasp_top10: "A07:2021-Identification and Authentication Failures",
        cwe_top25_rank: None,
        fix_summary: "Return uniform authentication failure responses and constant-time checks to prevent account enumeration.",
        fix_example: "Err(AuthError::InvalidCredentials)",
    },
    CweComplianceMeta {
        cwe_id: "CWE-214",
        cwe_name: "Invocation of Process Using Visible Sensitive Information",
        owasp_top10: "A02:2021-Cryptographic Failures",
        cwe_top25_rank: None,
        fix_summary: "Clear host environment variables in child/agent subprocesses and never pass secrets on CLI args.",
        fix_example: "Command::new(bin).env_clear().env(\"PATH\", safe_path)",
    },
    CweComplianceMeta {
        cwe_id: "CWE-223",
        cwe_name: "Omission of Security-relevant Information",
        owasp_top10: "A09:2021-Security Logging and Monitoring Failures",
        cwe_top25_rank: None,
        fix_summary: "Record actor identity, target scope, decision outcome, and trace digest in every security audit log.",
        fix_example: "audit.record(actor, target, decision, trace_id);",
    },
    CweComplianceMeta {
        cwe_id: "CWE-247",
        cwe_name: "Reliance on DNS Lookups in a Security Decision",
        owasp_top10: "A07:2021-Identification and Authentication Failures",
        cwe_top25_rank: None,
        fix_summary: "Authenticate peers via mTLS SPIFFE SVIDs or cryptographic signatures instead of reverse DNS.",
        fix_example: "verify_spiffe_svid(peer_cert, expected_id)?;",
    },
    CweComplianceMeta {
        cwe_id: "CWE-257",
        cwe_name: "Storing Passwords in a Recoverable Format",
        owasp_top10: "A02:2021-Cryptographic Failures",
        cwe_top25_rank: None,
        fix_summary: "Hash passwords exclusively with Argon2id or scrypt using unique per-user random salts.",
        fix_example: "argon2::hash_password(password, &salt)",
    },
    CweComplianceMeta {
        cwe_id: "CWE-270",
        cwe_name: "Privilege Context Switching Error",
        owasp_top10: "A01:2021-Broken Access Control",
        cwe_top25_rank: None,
        fix_summary: "Verify return codes when dropping privileges and isolate privileged workers in dedicated processes.",
        fix_example: "drop_privileges_checked(uid, gid)?;",
    },
    CweComplianceMeta {
        cwe_id: "CWE-271",
        cwe_name: "Privilege Dropping / Lowering Errors",
        owasp_top10: "A01:2021-Broken Access Control",
        cwe_top25_rank: None,
        fix_summary: "Run containers and agent sandboxes as non-root from startup and verify effective UID after drop.",
        fix_example: "assert_ne!(geteuid(), 0);",
    },
    CweComplianceMeta {
        cwe_id: "CWE-279",
        cwe_name: "Incorrect Execution-Assigned Permissions",
        owasp_top10: "A05:2021-Security Misconfiguration",
        cwe_top25_rank: None,
        fix_summary: "Grant minimal execute and read permissions on deployed scripts, binaries, and runtime sockets.",
        fix_example: "chmod 0750 /opt/app/bin/worker",
    },
    CweComplianceMeta {
        cwe_id: "CWE-296",
        cwe_name: "Improper Following of a Certificate's Chain of Trust",
        owasp_top10: "A07:2021-Identification and Authentication Failures",
        cwe_top25_rank: None,
        fix_summary: "Validate the complete X.509 certificate chain up to a pinned trusted root CA with path constraints.",
        fix_example: "verifier.verify_chain_strict(&leaf, &intermediates, &roots)?;",
    },
    CweComplianceMeta {
        cwe_id: "CWE-298",
        cwe_name: "Improper Validation of Certificate Expiration",
        owasp_top10: "A07:2021-Identification and Authentication Failures",
        cwe_top25_rank: None,
        fix_summary: "Enforce NotBefore/NotAfter certificate validity checks against trusted synchronized time.",
        fix_example: "tls_config.accept_expired_certs(false)",
    },
    CweComplianceMeta {
        cwe_id: "CWE-300",
        cwe_name: "Channel Accessible by Non-Endpoint",
        owasp_top10: "A02:2021-Cryptographic Failures",
        cwe_top25_rank: None,
        fix_summary: "Enforce strict TLS 1.3 or mutual TLS across all East-West, gRPC, and external API channels.",
        fix_example: "PeerAuthentication { mtls: Mode::STRICT }",
    },
    CweComplianceMeta {
        cwe_id: "CWE-308",
        cwe_name: "Use of Single-factor Authentication",
        owasp_top10: "A07:2021-Identification and Authentication Failures",
        cwe_top25_rank: None,
        fix_summary: "Require phishing-resistant WebAuthn/FIDO2 MFA for administrative and production operations.",
        fix_example: "require_mfa_amr(&claims, \"hwk\")?;",
    },
    CweComplianceMeta {
        cwe_id: "CWE-316",
        cwe_name: "Cleartext Storage of Sensitive Information in Memory",
        owasp_top10: "A02:2021-Cryptographic Failures",
        cwe_top25_rank: None,
        fix_summary: "Zeroize plaintext DEKs, private keys, and session secrets immediately after use and bound TTL.",
        fix_example: "dek.zeroize();",
    },
    CweComplianceMeta {
        cwe_id: "CWE-324",
        cwe_name: "Use of a Key Past its Expiration Date",
        owasp_top10: "A02:2021-Cryptographic Failures",
        cwe_top25_rank: None,
        fix_summary: "Enforce automated KMS/HSM key rotation and short-lived X.509 certificates (<= 90 days).",
        fix_example: "enable_key_rotation = true; cert_validity_days = 90;",
    },
    CweComplianceMeta {
        cwe_id: "CWE-339",
        cwe_name: "Small Seed Space in PRNG",
        owasp_top10: "A02:2021-Cryptographic Failures",
        cwe_top25_rank: None,
        fix_summary: "Seed tokens, nonces, and keys exclusively from OS CSPRNG with at least 128-256 bits of entropy.",
        fix_example: "getrandom::getrandom(&mut key_bytes)?;",
    },
    // Wave-21 Enterprise Real-World Security Maturity Catalog (+24 unique CWEs -> 296 CLI / 300 Console CWEs)
    CweComplianceMeta {
        cwe_id: "CWE-668",
        cwe_name: "Exposure of Resource to Wrong Sphere",
        owasp_top10: "A01:2021-Broken Access Control",
        cwe_top25_rank: None,
        fix_summary: "Restrict internal management, actuator, and introspection resources to authenticated internal spheres.",
        fix_example: "management.endpoints.web.exposure.include=health,info",
    },
    CweComplianceMeta {
        cwe_id: "CWE-697",
        cwe_name: "Incorrect Comparison",
        owasp_top10: "A07:2021-Identification and Authentication Failures",
        cwe_top25_rank: None,
        fix_summary: "Use strict type-safe and constant-time comparison primitives for authentication and authorization checks.",
        fix_example: "hmac::verify_constant_time(expected, actual)",
    },
    CweComplianceMeta {
        cwe_id: "CWE-835",
        cwe_name: "Loop with Unreachable Exit Condition ('Infinite Loop')",
        owasp_top10: "A04:2021-Insecure Design",
        cwe_top25_rank: None,
        fix_summary: "Enforce explicit iteration bounds and deadline budgets on all parser, retry, and tool loops.",
        fix_example: "for _ in 0..MAX_ITERATIONS { ... }",
    },
    CweComplianceMeta {
        cwe_id: "CWE-909",
        cwe_name: "Missing Initialization of Resource",
        owasp_top10: "A04:2021-Insecure Design",
        cwe_top25_rank: None,
        fix_summary: "Initialize security context, session state, and crypto parameters deterministically before use.",
        fix_example: "let mut ctx = SecurityContext::strict_default();",
    },
    CweComplianceMeta {
        cwe_id: "CWE-924",
        cwe_name: "Improper Enforcement of Message Integrity During Transmission",
        owasp_top10: "A08:2021-Software and Data Integrity Failures",
        cwe_top25_rank: None,
        fix_summary: "Protect all network RPC, webhook, and artifact transfers with AEAD TLS 1.3 and HMAC/signature verification.",
        fix_example: "verify_signature(&payload, &sig, &pub_key)?;",
    },
    CweComplianceMeta {
        cwe_id: "CWE-940",
        cwe_name: "Improper Verification of Source of a Communication Channel",
        owasp_top10: "A07:2021-Identification and Authentication Failures",
        cwe_top25_rank: None,
        fix_summary: "Validate client SPIFFE/mTLS certificates, WebSocket origins, and webhook source identities.",
        fix_example: "verify_origin_allowlist(origin)?;",
    },
    CweComplianceMeta {
        cwe_id: "CWE-1188",
        cwe_name: "Initialization of a Resource with an Insecure Default",
        owasp_top10: "A05:2021-Security Misconfiguration",
        cwe_top25_rank: None,
        fix_summary: "Use secure-by-default flags (autoescape=True, HttpOnly=True, Secure=True, SafeConstructor).",
        fix_example: "jinja2.Environment(autoescape=True)",
    },
    CweComplianceMeta {
        cwe_id: "CWE-1236",
        cwe_name: "Improper Neutralization of Formula Elements in a CSV File",
        owasp_top10: "A03:2021-Injection",
        cwe_top25_rank: None,
        fix_summary: "Prefix leading formula characters (=, +, -, @) or quote/escape exported CSV cells.",
        fix_example: "if cell.starts_with(['=', '+', '-', '@']) { format!(\"'{cell}\") }",
    },
    CweComplianceMeta {
        cwe_id: "CWE-1259",
        cwe_name: "Improper Restriction of Security Token Assignment",
        owasp_top10: "A01:2021-Broken Access Control",
        cwe_top25_rank: None,
        fix_summary: "Scope issued tokens to minimum required claims, audience, and tenant boundaries.",
        fix_example: "issue_token(sub, aud, tenant_id, Duration::from_secs(900))",
    },
    CweComplianceMeta {
        cwe_id: "CWE-1270",
        cwe_name: "Generation of Incorrect Security Tokens",
        owasp_top10: "A07:2021-Identification and Authentication Failures",
        cwe_top25_rank: None,
        fix_summary: "Generate reset, OAuth state, and session tokens using OS CSPRNG with at least 256 bits of entropy.",
        fix_example: "secrets.token_urlsafe(32)",
    },
    CweComplianceMeta {
        cwe_id: "CWE-1284",
        cwe_name: "Improper Validation of Specified Quantity in Input",
        owasp_top10: "A04:2021-Insecure Design",
        cwe_top25_rank: None,
        fix_summary: "Validate positive server-side quantities, prices, and batch limits before committing transactions.",
        fix_example: "ensure!(qty >= 1 && qty <= MAX_ORDER_QTY);",
    },
    CweComplianceMeta {
        cwe_id: "CWE-1289",
        cwe_name: "Improper Validation of Unsafe Equivalence in Input",
        owasp_top10: "A03:2021-Injection",
        cwe_top25_rank: None,
        fix_summary: "Normalize Unicode/path/URL encodings before allowlist verification and access control checks.",
        fix_example: "let norm = canonicalize_and_validate(input)?;",
    },
    CweComplianceMeta {
        cwe_id: "CWE-1390",
        cwe_name: "Weak Authentication",
        owasp_top10: "A07:2021-Identification and Authentication Failures",
        cwe_top25_rank: None,
        fix_summary: "Enforce phishing-resistant MFA, PKCE, and short-lived cryptographic credentials.",
        fix_example: "oauth_cfg.use_pkce(true).verify_state(true)",
    },
    CweComplianceMeta {
        cwe_id: "CWE-1391",
        cwe_name: "Use of Weak Credentials",
        owasp_top10: "A07:2021-Identification and Authentication Failures",
        cwe_top25_rank: None,
        fix_summary: "Reject hardcoded, default, or short signing secrets; inject high-entropy keys from a vault.",
        fix_example: "let secret = env::var(\"JWT_SIGNING_KEY\")?;",
    },
    CweComplianceMeta {
        cwe_id: "CWE-1392",
        cwe_name: "Use of Default Credentials",
        owasp_top10: "A07:2021-Identification and Authentication Failures",
        cwe_top25_rank: None,
        fix_summary: "Remove all default passwords/tokens and fail closed if runtime credentials are absent.",
        fix_example: "let pwd = load_secret_from_vault(\"db_password\")?;",
    },
    CweComplianceMeta {
        cwe_id: "CWE-1393",
        cwe_name: "Use of Default Password",
        owasp_top10: "A07:2021-Identification and Authentication Failures",
        cwe_top25_rank: None,
        fix_summary: "Require unique per-deployment rotated credentials provisioned via secret manager.",
        fix_example: "use_managed_identity_auth()",
    },
    CweComplianceMeta {
        cwe_id: "CWE-1420",
        cwe_name: "Exposure of Sensitive Information during Transient Execution",
        owasp_top10: "A02:2021-Cryptographic Failures",
        cwe_top25_rank: None,
        fix_summary: "Zeroize sensitive key buffers and isolate multi-tenant execution environments.",
        fix_example: "key_buf.zeroize();",
    },
    CweComplianceMeta {
        cwe_id: "CWE-1421",
        cwe_name: "Exposure of Sensitive Information in Shared Microarchitectural Structures",
        owasp_top10: "A04:2021-Insecure Design",
        cwe_top25_rank: None,
        fix_summary: "Use constant-time cryptographic libraries and avoid secret-dependent memory indexing.",
        fix_example: "subtle::ConstantTimeEq::ct_eq(a, b)",
    },
    CweComplianceMeta {
        cwe_id: "CWE-1426",
        cwe_name: "Improper Validation of Generative AI Output",
        owasp_top10: "A04:2021-Insecure Design",
        cwe_top25_rank: None,
        fix_summary: "Validate and schema-check all generative AI outputs before tool invocation or rendering.",
        fix_example: "let plan: TypedPlan = serde_json::from_str(&llm_out)?;",
    },
    CweComplianceMeta {
        cwe_id: "CWE-1427",
        cwe_name: "Improper Neutralization of Input Used for LLM Prompting",
        owasp_top10: "A03:2021-Injection",
        cwe_top25_rank: None,
        fix_summary: "Isolate untrusted content from system instructions and enforce typed tool-call schemas.",
        fix_example: "messages.push(Message::user_untrusted(raw_doc));",
    },
    CweComplianceMeta {
        cwe_id: "CWE-1428",
        cwe_name: "Reliance on HTTP instead of HTTPS",
        owasp_top10: "A02:2021-Cryptographic Failures",
        cwe_top25_rank: None,
        fix_summary: "Enforce HTTPS/TLS 1.2+ with HSTS across all service, registry, and webhook endpoints.",
        fix_example: "https://api.example.com/v1/resource",
    },
    CweComplianceMeta {
        cwe_id: "CWE-1429",
        cwe_name: "Missing Security-Relevant Feedback for Unexecuted Operations",
        owasp_top10: "A09:2021-Security Logging and Monitoring Failures",
        cwe_top25_rank: None,
        fix_summary: "Emit explicit fail-closed audit and coverage-limit records whenever checks or suppressions occur.",
        fix_example: "audit_log.record_denial(actor, rule_id, reason)?;",
    },
    CweComplianceMeta {
        cwe_id: "CWE-1431",
        cwe_name: "Driving Intermediate Cryptographic State/Module Output Directly to Output",
        owasp_top10: "A02:2021-Cryptographic Failures",
        cwe_top25_rank: None,
        fix_summary: "Use vetted AEAD/KDF constructions and never expose intermediate cipher state or raw DEKs.",
        fix_example: "aes_gcm.encrypt(nonce, plaintext)",
    },
    CweComplianceMeta {
        cwe_id: "CWE-1434",
        cwe_name: "Insecure Setting of Generative AI/ML Model Inference Parameters",
        owasp_top10: "A05:2021-Security Misconfiguration",
        cwe_top25_rank: None,
        fix_summary: "Enforce explicit max_tokens, top_k, timeout, and safety guardrail parameters on inference calls.",
        fix_example: "InferenceConfig { max_tokens: 2048, guardrail_fail_closed: true }",
    },
    // Wave-22 Enterprise 100/100 Maturity Catalog (+24 unique CWEs -> 320 CLI / 324 Console CWEs)
    CweComplianceMeta {
        cwe_id: "CWE-760",
        cwe_name: "Use of a One-Way Hash with a Predictable Salt",
        owasp_top10: "A02:2021-Cryptographic Failures",
        cwe_top25_rank: None,
        fix_summary: "Generate a unique >=16-byte CSPRNG salt per password or key derivation call.",
        fix_example: "pbkdf2_hmac('sha256', pwd, os.urandom(16), 600_000)",
    },
    CweComplianceMeta {
        cwe_id: "CWE-202",
        cwe_name: "Exposure of Sensitive Information Through Data Queries",
        owasp_top10: "A01:2021-Broken Access Control",
        cwe_top25_rank: None,
        fix_summary: "Enforce strict column projection and tenant/session filters on all data and vector queries.",
        fix_example: "query.filter(tenant_id == caller.tenant_id)",
    },
    CweComplianceMeta {
        cwe_id: "CWE-205",
        cwe_name: "Observable Behavioral Discrepancy",
        owasp_top10: "A07:2021-Identification and Authentication Failures",
        cwe_top25_rank: None,
        fix_summary: "Return uniform status codes and timing across invalid-user and invalid-password paths.",
        fix_example: "return Err(AuthError::InvalidCredentials);",
    },
    CweComplianceMeta {
        cwe_id: "CWE-210",
        cwe_name: "Self-generated Error Message Containing Sensitive Information",
        owasp_top10: "A05:2021-Security Misconfiguration",
        cwe_top25_rank: None,
        fix_summary: "Return opaque correlation IDs externally and log sanitized diagnostics internally.",
        fix_example: "json!({ \"error\": \"internal_error\", \"trace_id\": trace_id })",
    },
    CweComplianceMeta {
        cwe_id: "CWE-213",
        cwe_name: "Exposure of Sensitive Information Due to Incompatible Policies",
        owasp_top10: "A01:2021-Broken Access Control",
        cwe_top25_rank: None,
        fix_summary: "Harmonize IAM, admission webhook, and cache key policies under fail-closed defaults.",
        fix_example: "failurePolicy: Fail",
    },
    CweComplianceMeta {
        cwe_id: "CWE-221",
        cwe_name: "Information Loss or Omission",
        owasp_top10: "A09:2021-Security Logging and Monitoring Failures",
        cwe_top25_rank: None,
        fix_summary: "Preserve structured audit provenance and coverage limits without silent truncation.",
        fix_example: "audit.record(actor, action, digest)?;",
    },
    CweComplianceMeta {
        cwe_id: "CWE-222",
        cwe_name: "Truncation of Security-relevant Information",
        owasp_top10: "A09:2021-Security Logging and Monitoring Failures",
        cwe_top25_rank: None,
        fix_summary: "Never truncate hashes, signatures, or full authorization scopes before verification.",
        fix_example: "assert_eq!(digest.len(), 64);",
    },
    CweComplianceMeta {
        cwe_id: "CWE-224",
        cwe_name: "Obscured Security-relevant Information by Alternate Name",
        owasp_top10: "A05:2021-Security Misconfiguration",
        cwe_top25_rank: None,
        fix_summary: "Canonicalize header, host, and path aliases prior to policy evaluation and caching.",
        fix_example: "let canonical_host = allowlist.resolve(host)?;",
    },
    CweComplianceMeta {
        cwe_id: "CWE-228",
        cwe_name: "Improper Handling of Syntactically Invalid Structure",
        owasp_top10: "A03:2021-Injection",
        cwe_top25_rank: None,
        fix_summary: "Reject malformed HTTP headers, JWTs, and archive entries fail-closed.",
        fix_example: "http_parser.strict_rfc9112(true)",
    },
    CweComplianceMeta {
        cwe_id: "CWE-229",
        cwe_name: "Improper Handling of Values",
        owasp_top10: "A04:2021-Insecure Design",
        cwe_top25_rank: None,
        fix_summary: "Validate bounds, units, and types on all untrusted numeric and configuration values.",
        fix_example: "let limit = req_limit.clamp(1, MAX_PAGE_SIZE);",
    },
    CweComplianceMeta {
        cwe_id: "CWE-230",
        cwe_name: "Improper Handling of Missing Values",
        owasp_top10: "A04:2021-Insecure Design",
        cwe_top25_rank: None,
        fix_summary: "Fail closed when required security headers, timestamps, or policy justifications are absent.",
        fix_example: "let ts = header.ok_or(Err::MissingTimestamp)?;",
    },
    CweComplianceMeta {
        cwe_id: "CWE-233",
        cwe_name: "Improper Handling of Parameters",
        owasp_top10: "A03:2021-Injection",
        cwe_top25_rank: None,
        fix_summary: "Bind typed request parameters explicitly and reject unexpected override fields.",
        fix_example: "let payload: StrictDto = serde_json::from_str(body)?;",
    },
    CweComplianceMeta {
        cwe_id: "CWE-234",
        cwe_name: "Failure to Handle Missing Parameter",
        owasp_top10: "A04:2021-Insecure Design",
        cwe_top25_rank: None,
        fix_summary: "Require explicit non-empty security parameters such as webhook tolerance and fanout caps.",
        fix_example: "ensure!(tolerance_secs > 0 && tolerance_secs <= 300);",
    },
    CweComplianceMeta {
        cwe_id: "CWE-235",
        cwe_name: "Improper Handling of Extra Parameters",
        owasp_top10: "A03:2021-Injection",
        cwe_top25_rank: None,
        fix_summary: "Reject unknown/extra fields with deny_unknown_fields on security-sensitive DTOs.",
        fix_example: "#[serde(deny_unknown_fields)] struct AuthReq { ... }",
    },
    CweComplianceMeta {
        cwe_id: "CWE-237",
        cwe_name: "Improper Handling of Structural Elements",
        owasp_top10: "A03:2021-Injection",
        cwe_top25_rank: None,
        fix_summary: "Validate AST, YAML, XML, and archive structural boundaries strictly before processing.",
        fix_example: "tar.extractall(dest, filter='data')",
    },
    CweComplianceMeta {
        cwe_id: "CWE-238",
        cwe_name: "Improper Handling of Incomplete Structural Elements",
        owasp_top10: "A04:2021-Insecure Design",
        cwe_top25_rank: None,
        fix_summary: "Verify complete multipart, JSON, and certificate chains before accepting requests.",
        fix_example: "verify_full_cert_chain(&chain, &root_store)?;",
    },
    CweComplianceMeta {
        cwe_id: "CWE-240",
        cwe_name: "Improper Handling of Inconsistent Structural Elements",
        owasp_top10: "A03:2021-Injection",
        cwe_top25_rank: None,
        fix_summary: "Reject ambiguous Transfer-Encoding + Content-Length or conflicting Host headers.",
        fix_example: "if has_te && has_cl { return StatusCode::BAD_REQUEST; }",
    },
    CweComplianceMeta {
        cwe_id: "CWE-245",
        cwe_name: "J2EE Bad Practices: Direct Management of Connections",
        owasp_top10: "A05:2021-Security Misconfiguration",
        cwe_top25_rank: None,
        fix_summary: "Use managed TLS connection pools with bounded timeouts and pinned certificates.",
        fix_example: "DataSource ds = ManagedPool.createTlsPool(cfg);",
    },
    CweComplianceMeta {
        cwe_id: "CWE-246",
        cwe_name: "J2EE Bad Practices: Direct Use of Sockets",
        owasp_top10: "A05:2021-Security Misconfiguration",
        cwe_top25_rank: None,
        fix_summary: "Route outbound traffic through SSRF-guarded, IP-pinned TLS HTTP clients.",
        fix_example: "ssrf_client.get_pinned(validated_url).await?",
    },
    CweComplianceMeta {
        cwe_id: "CWE-260",
        cwe_name: "Password in Configuration File",
        owasp_top10: "A07:2021-Identification and Authentication Failures",
        cwe_top25_rank: None,
        fix_summary: "Inject runtime credentials from Key Vault/KMS or workload identity instead of static configs.",
        fix_example: "let secret = vault.read_secret(\"db/password\").await?;",
    },
    CweComplianceMeta {
        cwe_id: "CWE-261",
        cwe_name: "Weak Encoding for Password",
        owasp_top10: "A02:2021-Cryptographic Failures",
        cwe_top25_rank: None,
        fix_summary: "Hash passwords with Argon2id or PBKDF2-HMAC-SHA256 (>=600k iterations), never Base64/reversible encoding.",
        fix_example: "argon2::Argon2::default().hash_password(pwd, &salt)",
    },
    CweComplianceMeta {
        cwe_id: "CWE-293",
        cwe_name: "Using Referer Field for Authentication",
        owasp_top10: "A07:2021-Identification and Authentication Failures",
        cwe_top25_rank: None,
        fix_summary: "Authenticate requests with cryptographic tokens/mTLS and explicit CSRF nonces, never Referer/XFF.",
        fix_example: "verify_csrf_token(&session, &req_token)?;",
    },
    CweComplianceMeta {
        cwe_id: "CWE-303",
        cwe_name: "Incorrect Implementation of Authentication Algorithm",
        owasp_top10: "A07:2021-Identification and Authentication Failures",
        cwe_top25_rank: None,
        fix_summary: "Pin exact JWT asymmetric algorithm (RS256/ES256/EdDSA) and prohibit HS256/none mixing.",
        fix_example: "Validation::new(Algorithm::ES256)",
    },
    CweComplianceMeta {
        cwe_id: "CWE-309",
        cwe_name: "Use of Password System for Primary Authentication",
        owasp_top10: "A07:2021-Identification and Authentication Failures",
        cwe_top25_rank: None,
        fix_summary: "Prefer federated OIDC workload identity, Passkeys/WebAuthn, and mTLS over static passwords.",
        fix_example: "auth.require_federated_workload_identity()",
    },
    // Wave-23 Enterprise Global-Leader Maturity Catalog (+24 unique CWEs -> 344 CLI / 348 Console CWEs)
    CweComplianceMeta {
        cwe_id: "CWE-317",
        cwe_name: "Cleartext Storage of Sensitive Information in GUI",
        owasp_top10: "A02:2021-Cryptographic Failures",
        cwe_top25_rank: None,
        fix_summary: "Mask credentials in UI fields, clipboard, and frontend state stores.",
        fix_example: "<input type=\"password\" autocomplete=\"off\" />",
    },
    CweComplianceMeta {
        cwe_id: "CWE-318",
        cwe_name: "Cleartext Storage of Sensitive Information in Executable",
        owasp_top10: "A02:2021-Cryptographic Failures",
        cwe_top25_rank: None,
        fix_summary: "Never embed production secrets or DB URIs into compiled binaries or frontend bundles.",
        fix_example: "let dsn = env::var(\"DATABASE_URL\")?;",
    },
    CweComplianceMeta {
        cwe_id: "CWE-332",
        cwe_name: "Insufficient Entropy in PRNG",
        owasp_top10: "A02:2021-Cryptographic Failures",
        cwe_top25_rank: None,
        fix_summary: "Use OS-backed CSPRNG (`getrandom`, `secrets`, `crypto.randomBytes`) for cryptographic values.",
        fix_example: "secrets.token_bytes(32)",
    },
    CweComplianceMeta {
        cwe_id: "CWE-334",
        cwe_name: "Small Space of Random Values",
        owasp_top10: "A02:2021-Cryptographic Failures",
        cwe_top25_rank: None,
        fix_summary: "Generate at least 128-256 bits of random entropy for nonces, session IDs, and keys.",
        fix_example: "crypto.randomBytes(32).toString('base64url')",
    },
    CweComplianceMeta {
        cwe_id: "CWE-341",
        cwe_name: "Predictable from Observable State",
        owasp_top10: "A02:2021-Cryptographic Failures",
        cwe_top25_rank: None,
        fix_summary: "Never derive security tokens or ECDSA nonces from timestamps, PIDs, or counters.",
        fix_example: "ecdsa_sign(msg, key, rfc6979=True)",
    },
    CweComplianceMeta {
        cwe_id: "CWE-342",
        cwe_name: "Predictable Exact Value from Previous Values",
        owasp_top10: "A02:2021-Cryptographic Failures",
        cwe_top25_rank: None,
        fix_summary: "Use cryptographically unpredictable generators for reset tokens and correlation secrets.",
        fix_example: "OsRng.fill_bytes(&mut nonce);",
    },
    CweComplianceMeta {
        cwe_id: "CWE-343",
        cwe_name: "Predictable Value Range from Previous Values",
        owasp_top10: "A02:2021-Cryptographic Failures",
        cwe_top25_rank: None,
        fix_summary: "Eliminate bounded predictable ranges in CSRF tokens and OTP challenges.",
        fix_example: "let otp = csprng_uniform(1_000_000);",
    },
    CweComplianceMeta {
        cwe_id: "CWE-344",
        cwe_name: "Use of Invariant Value in Dynamically Changing Context",
        owasp_top10: "A04:2021-Insecure Design",
        cwe_top25_rank: None,
        fix_summary: "Generate fresh per-request salts, nonces, and IVs rather than reusing static constants.",
        fix_example: "let iv = random_nonce_96bit();",
    },
    CweComplianceMeta {
        cwe_id: "CWE-351",
        cwe_name: "Insufficient Type Distinction",
        owasp_top10: "A03:2021-Injection",
        cwe_top25_rank: None,
        fix_summary: "Validate strict runtime types and reject polymorphic type-confusion payloads.",
        fix_example: "let dto: StrictOrder = serde_json::from_slice(body)?;",
    },
    CweComplianceMeta {
        cwe_id: "CWE-356",
        cwe_name: "Product UI does not Warn User of Unsafe Actions",
        owasp_top10: "A04:2021-Insecure Design",
        cwe_top25_rank: None,
        fix_summary: "Require explicit confirmation and distinct human approval before destructive operations.",
        fix_example: "hil_policy(require_distinct_human=True)",
    },
    CweComplianceMeta {
        cwe_id: "CWE-357",
        cwe_name: "Insufficient UI Warning of Dangerous Operations",
        owasp_top10: "A04:2021-Insecure Design",
        cwe_top25_rank: None,
        fix_summary: "Surface clear blast-radius and irreversible impact notices before action execution.",
        fix_example: "confirm_blast_radius(target_scope, rollback_plan)?;",
    },
    CweComplianceMeta {
        cwe_id: "CWE-360",
        cwe_name: "Trust of System Event Data",
        owasp_top10: "A08:2021-Software and Data Integrity Failures",
        cwe_top25_rank: None,
        fix_summary: "Verify event origin, schema, and cryptographic signature before handling postMessage or webhooks.",
        fix_example: "if event.origin !== EXPECTED_ORIGIN { return; }",
    },
    CweComplianceMeta {
        cwe_id: "CWE-368",
        cwe_name: "Context Switching Race Condition",
        owasp_top10: "A04:2021-Insecure Design",
        cwe_top25_rank: None,
        fix_summary: "Use atomic transactions and row-level locks across security-sensitive state transitions.",
        fix_example: "BEGIN; SELECT balance FROM acct WHERE id=$1 FOR UPDATE; COMMIT;",
    },
    CweComplianceMeta {
        cwe_id: "CWE-371",
        cwe_name: "State Visibility Issues",
        owasp_top10: "A04:2021-Insecure Design",
        cwe_top25_rank: None,
        fix_summary: "Isolate container/process namespaces (`shareProcessNamespace: false`, `pid` isolated).",
        fix_example: "shareProcessNamespace: false",
    },
    CweComplianceMeta {
        cwe_id: "CWE-372",
        cwe_name: "Incomplete Internal State Distinction",
        owasp_top10: "A04:2021-Insecure Design",
        cwe_top25_rank: None,
        fix_summary: "Separate authenticated, anonymous, and privileged state machines explicitly.",
        fix_example: "enum AuthState { Anonymous, Authenticated(Principal) }",
    },
    CweComplianceMeta {
        cwe_id: "CWE-374",
        cwe_name: "Passing Mutable Objects to an Untrusted Method",
        owasp_top10: "A04:2021-Insecure Design",
        cwe_top25_rank: None,
        fix_summary: "Expose minimal frozen capability bridges (`contextBridge`) instead of mutable host handles.",
        fix_example: "contextBridge.exposeInMainWorld('api', Object.freeze({ ping }))",
    },
    CweComplianceMeta {
        cwe_id: "CWE-375",
        cwe_name: "Returning a Mutable Object to an Untrusted Caller",
        owasp_top10: "A04:2021-Insecure Design",
        cwe_top25_rank: None,
        fix_summary: "Return defensive copies or read-only views across trust boundaries.",
        fix_example: "Ok(state.snapshot_readonly())",
    },
    CweComplianceMeta {
        cwe_id: "CWE-379",
        cwe_name: "Creation of Temporary File in Directory with Insecure Permissions",
        owasp_top10: "A01:2021-Broken Access Control",
        cwe_top25_rank: None,
        fix_summary: "Create temporary DB/files in private 0700 directories with `O_NOFOLLOW` and 0600 modes.",
        fix_example: "sqlite3.connect('/var/lib/app/private.db')",
    },
    CweComplianceMeta {
        cwe_id: "CWE-382",
        cwe_name: "J2EE Bad Practices: Use of System.exit()",
        owasp_top10: "A05:2021-Security Misconfiguration",
        cwe_top25_rank: None,
        fix_summary: "Return structured errors and allow graceful shutdown hooks rather than abrupt process exit.",
        fix_example: "return Err(ServiceError::ConfigInvalid);",
    },
    CweComplianceMeta {
        cwe_id: "CWE-392",
        cwe_name: "Missing Report of Error Condition",
        owasp_top10: "A09:2021-Security Logging and Monitoring Failures",
        cwe_top25_rank: None,
        fix_summary: "Propagate and audit every security verification failure fail-closed.",
        fix_example: "verify_signature(&msg, &sig)?;",
    },
    CweComplianceMeta {
        cwe_id: "CWE-393",
        cwe_name: "Return of Wrong Status Code",
        owasp_top10: "A09:2021-Security Logging and Monitoring Failures",
        cwe_top25_rank: None,
        fix_summary: "Return exact 401/403/429/400 status codes on auth, rate-limit, and validation denials.",
        fix_example: "return StatusCode::FORBIDDEN;",
    },
    CweComplianceMeta {
        cwe_id: "CWE-394",
        cwe_name: "Unexpected Status Code or Return Value",
        owasp_top10: "A09:2021-Security Logging and Monitoring Failures",
        cwe_top25_rank: None,
        fix_summary: "Enforce strict fail-closed handling of unexpected downstream/tool status codes.",
        fix_example: "match status { StatusCode::OK => ..., _ => return Err(Denied) }",
    },
    CweComplianceMeta {
        cwe_id: "CWE-395",
        cwe_name: "Use of NullPointerException Catch to Detect NULL Pointer Dereference",
        owasp_top10: "A04:2021-Insecure Design",
        cwe_top25_rank: None,
        fix_summary: "Validate optional inputs explicitly before dereference instead of catching runtime faults.",
        fix_example: "let val = opt.ok_or(ValidationError::Missing)?;",
    },
    CweComplianceMeta {
        cwe_id: "CWE-397",
        cwe_name: "Declaration of Throws for Generic Exception",
        owasp_top10: "A05:2021-Security Misconfiguration",
        cwe_top25_rank: None,
        fix_summary: "Use typed domain errors to prevent accidental leakage of internal exception traces.",
        fix_example: "fn handle() -> Result<Response, DomainError>",
    },
];

/// Filters findings by `--rule-pack all|cwe-top25|owasp|owasp-api|ai-llm|crypto|iac|k8s|azure-iac|multicloud|supply-chain|frameworks|mobile-serverless|pqc|agentic-mcp|privacy-compliance|distributed|mlops-data|embedded-ot|smart-contract|browser-client|identity-iam|observability-audit|runtime-kernel|policy-vault-db|mitre-attack|provenance-signing|network-gateway|finops-safety|multitenant-saas|cicd-top10|memory-concurrency|genai-rag-atlas|realtime-rpc|zerotrust-mesh|pki-kms-hsm|tool-isolation|secrets`.
#[must_use]
pub fn matches_rule_pack(pack: &str, rule_id: &str, cwe_id: &str) -> bool {
    match pack.trim().to_ascii_lowercase().as_str() {
        "" | "all" => true,
        "cwe-top25" | "top25" => lookup_cwe_meta(cwe_id).is_some_and(|m| m.cwe_top25_rank.is_some()),
        "owasp" | "owasp-top10" => lookup_cwe_meta(cwe_id).is_some_and(|m| m.owasp_top10.starts_with('A')),
        "owasp-api" | "api" | "web-api" => {
            rule_id.contains("/api-")
                || rule_id.contains("/client-")
                || rule_id.contains("idor")
                || rule_id.contains("cors")
                || rule_id.contains("graphql")
                || rule_id.contains("jwt")
                || rule_id.contains("mass-assignment")
                || cwe_id.eq_ignore_ascii_case("CWE-639")
                || cwe_id.eq_ignore_ascii_case("CWE-942")
        }
        "ai-llm" | "llm" | "ai" => {
            rule_id.contains("llm-")
                || rule_id.contains("ml-")
                || rule_id.contains("mlops-")
                || rule_id.contains("mcp-")
                || rule_id.contains("agent-")
                || rule_id.contains("/genai-")
                || cwe_id.eq_ignore_ascii_case("CWE-74")
                || cwe_id.eq_ignore_ascii_case("CWE-285")
                || cwe_id.eq_ignore_ascii_case("CWE-754")
        }
        "crypto" | "tls" => {
            rule_id.contains("crypto-")
                || rule_id.contains("pqc-")
                || rule_id.contains("tls")
                || rule_id.contains("prng")
                || rule_id.contains("hash")
                || rule_id.contains("jwt")
                || matches!(
                    cwe_id,
                    "CWE-295"
                        | "CWE-297"
                        | "CWE-319"
                        | "CWE-320"
                        | "CWE-323"
                        | "CWE-326"
                        | "CWE-327"
                        | "CWE-328"
                        | "CWE-329"
                        | "CWE-330"
                        | "CWE-337"
                        | "CWE-338"
                        | "CWE-347"
                        | "CWE-757"
                        | "CWE-780"
                        | "CWE-916"
                )
        }
        "pqc" | "quantum" | "cbom" => rule_id.contains("/pqc-"),
        "agentic-mcp" | "agentic" | "mcp" => rule_id.contains("/mcp-") || rule_id.contains("/agent-"),
        "privacy-compliance" | "privacy" | "pci" | "gdpr" | "hipaa" => {
            rule_id.contains("/pci-")
                || rule_id.contains("/gdpr-")
                || rule_id.contains("/hipaa-")
                || rule_id.contains("/fintech-")
                || rule_id.contains("/privacy-")
        }
        "distributed" | "messaging" | "resilience" => rule_id.contains("/dist-"),
        "mlops-data" | "mlops" | "data" => rule_id.contains("/mlops-"),
        "embedded-ot" | "embedded" | "iot" | "ot" => {
            rule_id.contains("/iot-") || rule_id.contains("/ot-") || rule_id.contains("/embedded-")
        }
        "smart-contract" | "web3" | "ledger" => {
            rule_id.contains("/sc-reentrancy")
                || rule_id.contains("/sc-tx-origin")
                || rule_id.contains("/sc-delegatecall")
                || rule_id.contains("/sc-selfdestruct")
                || rule_id.contains("/sc-weak-onchain")
                || rule_id.contains("/sc-solana")
                || rule_id.contains("/sc-ecrecover")
                || rule_id.contains("/sc-price-oracle")
                || rule_id.contains("/sc-unchecked-ledger")
                || rule_id.contains("/sc-private-key")
        }
        "browser-client" | "browser" | "wasm" | "client" => rule_id.contains("/client-"),
        "identity-iam" | "iam" | "oidc" | "webauthn" => rule_id.contains("/iam-"),
        "observability-audit" | "observability" | "siem" | "audit" => rule_id.contains("/obs-"),
        "runtime-kernel" | "kernel" | "ebpf" | "runtime" => rule_id.contains("/rt-"),
        "policy-vault-db" | "opa" | "vault" | "database" => {
            rule_id.contains("/db-")
                || rule_id.contains("/vault-")
                || rule_id.contains("/opa-")
                || rule_id.contains("/policy-")
        }
        "mitre-attack" | "attack" | "threat-hunt" => rule_id.contains("/attck-"),
        "provenance-signing" | "provenance" | "slsa" | "cosign" => rule_id.contains("/prov-"),
        "network-gateway" | "gateway" | "ingress" | "waf" => rule_id.contains("/net-"),
        "finops-safety" | "finops" | "safeguards" => {
            rule_id.contains("/finops-") || rule_id.contains("/safety-")
        }
        "multitenant-saas" | "multitenant" | "saas-isolation" => rule_id.contains("/mt-"),
        "cicd-top10" | "cicd" | "github-actions" => {
            rule_id.contains("/cicd-") || rule_id.contains("gha-")
        }
        "memory-concurrency" | "mem-conc" | "toctou" | "race" => {
            rule_id.contains("/mem-") || rule_id.contains("/conc-")
        }
        "genai-rag-atlas" | "atlas" | "rag-security" | "model-supply-chain" => {
            rule_id.contains("/genai-")
        }
        "realtime-rpc" | "graphql" | "grpc" | "websocket" => rule_id.contains("/rpc-"),
        "zerotrust-mesh" | "zerotrust" | "spiffe" | "mesh" => rule_id.contains("/zt-"),
        "pki-kms-hsm" | "pki" | "kms" | "hsm" | "x509" => rule_id.contains("/pki-"),
        "tool-isolation" | "computer-use" | "sandbox" => rule_id.contains("/tool-iso-"),
        "iac" | "cloud" => {
            rule_id.contains("iac-")
                || rule_id.contains("k8s-")
                || rule_id.contains("azure-iac-")
                || rule_id.contains("aws-iac-")
                || rule_id.contains("gcp-iac-")
                || rule_id.contains("mesh-")
                || rule_id.contains("gitops-")
                || rule_id.contains("helm-")
                || rule_id.contains("gha-")
                || rule_id.contains("docker")
        }
        "k8s" | "kubernetes" => rule_id.contains("k8s-") || rule_id.contains("mesh-") || rule_id.contains("helm-"),
        "azure-iac" | "azure" => rule_id.contains("azure-iac-") || rule_id.contains("iac-azure"),
        "multicloud" | "aws-gcp" => {
            rule_id.contains("aws-iac-")
                || rule_id.contains("gcp-iac-")
                || rule_id.contains("azure-iac-")
                || rule_id.contains("mesh-")
                || rule_id.contains("gitops-")
                || rule_id.contains("helm-")
        }
        "supply-chain" | "ci" => {
            rule_id.contains("/sc-")
                || rule_id.contains("/prov-")
                || rule_id.contains("/cicd-")
                || rule_id.contains("gha-")
                || rule_id.contains("dockerfile-")
                || cwe_id.eq_ignore_ascii_case("CWE-494")
                || cwe_id.eq_ignore_ascii_case("CWE-506")
                || cwe_id.eq_ignore_ascii_case("CWE-829")
        }
        "frameworks" | "backend" => rule_id.contains("/fw-"),
        "mobile-serverless" | "mobile" | "serverless" | "masvs" => {
            rule_id.contains("/mobile-")
                || rule_id.contains("/serverless-")
                || rule_id.contains("/edge-")
                || rule_id.contains("/oauth-")
                || rule_id.contains("/privacy-")
        }
        "orm-di-reflection" | "orm" | "di" | "reflection" => {
            rule_id.contains("/orm-") || rule_id.contains("/di-")
        }
        "deser-ssti-xxe" | "ssti" | "deser" | "xxe" => {
            rule_id.contains("/ssti-")
                || rule_id.contains("/deser-")
                || rule_id.contains("/xxe-")
                || rule_id.contains("deserialization")
        }
        "authz-business-logic" | "authz" | "business-logic" => {
            rule_id.contains("/authz-") || rule_id.contains("/biz-")
        }
        "sbom-vex-supply-chain" | "sbom-vex" | "vex" => {
            rule_id.contains("/sc-typosquat")
                || rule_id.contains("/sc-unverified-binary")
                || rule_id.contains("/sc-git-submodule")
                || rule_id.contains("/sc-docker-add")
                || rule_id.contains("/sc-container-secrets")
                || rule_id.contains("/sc-helm-")
                || rule_id.contains("/sc-terraform-provider")
                || rule_id.contains("/sc-npm-lifecycle")
                || rule_id.contains("/sc-cargo-build-rs")
                || rule_id.contains("/sc-vex-")
        }
        "cloud-iam-k8s-drift" | "cloud-iam" | "k8s-drift" => {
            rule_id.contains("/iam-aws-")
                || rule_id.contains("/iam-azure-")
                || rule_id.contains("/iam-gcp-")
                || rule_id.contains("/k8s-admission-")
                || rule_id.contains("/k8s-etcd-")
                || rule_id.contains("/k8s-default-serviceaccount")
                || rule_id.contains("/k8s-ingress-snippet")
                || rule_id.contains("/cloud-s3-gcs-blob-versioning")
                || rule_id.contains("/cloud-kms-key-deletion")
                || rule_id.contains("/cloud-imds-v1-hop-limit")
        }
        "api-abuse-ssrf" | "api-abuse" => {
            rule_id.contains("/api-ssrf-dns-rebinding")
                || rule_id.contains("/api-ssrf-redirect-follow")
                || rule_id.contains("/api-rate-limit-bypass")
                || rule_id.contains("/api-webhook-missing")
                || rule_id.contains("/api-file-upload-")
                || rule_id.contains("/api-zip-slip-")
                || rule_id.contains("/api-http-request-smuggling")
                || rule_id.contains("/api-xxe-svg-pdf")
                || rule_id.contains("/api-pagination-unbounded")
                || rule_id.contains("/api-cache-poisoning")
        }
        "ai-agent-runtime" | "agent-runtime" => rule_id.contains("/ai-agent-"),
        "crypto-secrets-compliance" | "crypto-compliance" => rule_id.contains("/crypto-"),
        "db-storage-security" | "db-security" => rule_id.contains("/db-"),
        "frontend-spa-mobile" | "spa-mobile" => {
            rule_id.contains("/spa-") || rule_id.contains("/mobile-")
        }
        "devsecops-iac-helm" | "iac-helm" => {
            rule_id.contains("/iac-tf-")
                || rule_id.contains("/iac-k8s-")
                || rule_id.contains("/iac-docker-compose")
                || rule_id.contains("/iac-azure-kv")
                || rule_id.contains("/iac-azure-aks")
                || rule_id.contains("/iac-github-actions-artifact")
                || rule_id.contains("/iac-helm-secret")
        }
        "exploit-chain-resilience" | "exploit-chain" => rule_id.contains("/chain-"),
        "secrets" | "secret" => {
            rule_id.contains("secret")
                || rule_id.contains("token-literal")
                || rule_id.contains("private-key")
                || rule_id.contains("signing-key")
                || rule_id.contains("acme-dns-token")
                || rule_id.contains("build-arg")
                || rule_id.contains("credential-in-tool-trace")
                || rule_id.contains("hardcoded-creds")
                || cwe_id.eq_ignore_ascii_case("CWE-798")
        }
        _ => true,
    }
}

/// Returns the canonical list of 50 supported CLI/Console rule packs.
#[must_use]
pub fn supported_rule_packs() -> &'static [&'static str] {
    &[
        "all",
        "cwe-top25",
        "owasp",
        "owasp-api",
        "ai-llm",
        "crypto",
        "iac",
        "k8s",
        "azure-iac",
        "multicloud",
        "supply-chain",
        "frameworks",
        "mobile-serverless",
        "pqc",
        "agentic-mcp",
        "privacy-compliance",
        "distributed",
        "mlops-data",
        "embedded-ot",
        "smart-contract",
        "browser-client",
        "identity-iam",
        "observability-audit",
        "runtime-kernel",
        "policy-vault-db",
        "mitre-attack",
        "provenance-signing",
        "network-gateway",
        "finops-safety",
        "multitenant-saas",
        "cicd-top10",
        "memory-concurrency",
        "genai-rag-atlas",
        "realtime-rpc",
        "zerotrust-mesh",
        "pki-kms-hsm",
        "tool-isolation",
        "orm-di-reflection",
        "deser-ssti-xxe",
        "authz-business-logic",
        "sbom-vex-supply-chain",
        "cloud-iam-k8s-drift",
        "api-abuse-ssrf",
        "ai-agent-runtime",
        "crypto-secrets-compliance",
        "db-storage-security",
        "frontend-spa-mobile",
        "devsecops-iac-helm",
        "exploit-chain-resilience",
        "secrets",
    ]
}

/// Looks up compliance metadata (OWASP Top 10, CWE Top 25 rank, Auto-Fix guidance) by CWE ID.
#[must_use]
pub fn lookup_cwe_meta(cwe_id: &str) -> Option<&'static CweComplianceMeta> {
    let norm = cwe_id.trim().to_ascii_uppercase();
    CWE_COMPLIANCE_CATALOG
        .iter()
        .find(|m| m.cwe_id.eq_ignore_ascii_case(&norm))
}

/// Parses an audited inline suppression comment (`fdai-ignore: <rule-id|*> reason=<justification>`).
/// Fail-Closed: suppressions WITHOUT an explicit non-empty `reason=` (minimum 6 chars) are REJECTED
/// so engineers cannot silently hide security findings without an audit trail.
#[must_use]
pub fn parse_audited_inline_suppression(line_text: &str, line_num: u32) -> Option<InlineSuppressionDirective> {
    let lower = line_text.to_ascii_lowercase();
    let idx = lower.find("fdai-ignore:")?;
    let rest = line_text[idx + "fdai-ignore:".len()..].trim();
    let rest_low = rest.to_ascii_lowercase();
    let reason_pos = rest_low.find("reason=")?;
    let rule_id = rest[..reason_pos].trim().trim_end_matches([',', ';']).trim();
    let reason = rest[reason_pos + "reason=".len()..]
        .trim()
        .trim_end_matches("*/")
        .trim_end_matches("-->")
        .trim()
        .trim_matches(['"', '\''])
        .trim();
    if rule_id.is_empty() || reason.len() < 6 {
        return None;
    }
    Some(InlineSuppressionDirective {
        rule_id: rule_id.to_owned(),
        reason: reason.to_owned(),
        line: line_num,
    })
}

/// Checks whether a finding on `(rule_id, line)` matches an audited suppression directive
/// on the same line or immediately preceding line (`line - 1`).
#[must_use]
pub fn find_matching_suppression<'a>(
    directives: &'a [InlineSuppressionDirective],
    rule_id: &str,
    finding_line: u32,
) -> Option<&'a InlineSuppressionDirective> {
    directives.iter().find(|d| {
        (d.line == finding_line || d.line.saturating_add(1) == finding_line)
            && (d.rule_id == "*" || d.rule_id.eq_ignore_ascii_case(rule_id))
    })
}
