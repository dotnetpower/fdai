---
title: EASM Detection Taxonomy and FDAI Coverage Matrix
---

# EASM Detection Taxonomy and FDAI Coverage Matrix

This document catalogs the 12 detection domains and concrete check families used across major
External Attack Surface Management (EASM) platforms - Microsoft Defender EASM, Censys ASM, Palo Alto
Cortex Xpanse, and Criminal IP ASM - and maps each domain to FDAI's detection tiers, terminology,
current coverage, and rollout priority.

> **Scope:** This taxonomy defines what FDAI should detect and how each finding is classified. It
> separates confirmed Common Vulnerabilities and Exposures (CVE) and CISA Known Exploited
> Vulnerabilities (KEV) from exposure risks and pre-check signals. It does not authorize active
> exploitation or unverified third-party scanning.

> **Status:** Inside-Out coverage for cloud misconfigurations, Azure public data exposure, CISA
> KEV/MSRC feeds, and Entra ID sign-in attacks is implemented. Outside-In EASM detectors across the
> 12 domains are specified here for phased implementation. See the
> [implementation ledger](../../roadmap-implementation/operations/easm-detection-taxonomy.md).

## Design at a glance

Commercial EASM platforms expose 400 to 700+ exposure and misconfiguration rules alongside thousands
of CVE signatures. Grouping them into 12 orthogonal domains lets FDAI implement deterministic
Pure-Rust rules (T0, deterministic rules; T1, lightweight similarity reuse) for repeatable checks,
reserve T2 (grounded LLM reasoning) strictly for ambiguous visual or contextual interpretation, and
eliminate duplicate alerts between Inside-Out cloud telemetry and Outside-In scans.

Example: an exposed `staging-db.example.com:5432` record triggers Domain 1 (unmanaged Shadow IT
staging host) and Domain 3 (PostgreSQL public exposure). FDAI merges both signals onto one
canonical `Finding` with priority `P0` and links it to `remediate.disable-public-access`.

## Master 12-domain EASM detection catalog

### 1. Asset discovery, Shadow IT, and attack-surface drift

- **Unmanaged external assets (Shadow IT):** Subdomains, hosts, public IPs, IP blocks, and ASNs
  linked to organizational seeds that are absent from enrolled cloud inventories.
- **Unmanaged cloud resources:** Public assets hosted on Azure, AWS, or GCP outside monitored
  subscriptions or CSPM coverage.
- **Daily inventory drift:** Newly exposed hosts, ports, certificates, or removed/stale assets.
- **Non-production exposure:** Internet-accessible `dev`, `stg`, `test`, `qa`, `uat`, `old`, and
  `backup` subdomains that typically carry weaker MFA, WAF, and patch controls.
- **Hosting and supply-chain sprawl:** Fragmented cloud/ASN ownership and third-party JavaScript,
  CDN, or SaaS dependencies embedded in public web pages.

### 2. Remote access, authentication, and administrative interfaces

> This domain represents the highest attacker return on investment (ROI) for AI-automated campaigns
> such as ARTEX-class frameworks.

- **Login and authentication portals:** Plaintext HTTP login forms, weak-SSL login pages,
  standalone ID/password forms without SSO delegation, missing CAPTCHA/bot protection, and exposed
  self-registration or password-recovery flows that risk user enumeration.
- **SSL VPN and remote-access gateways:** FortiGate, Ivanti (Pulse), Palo Alto GlobalProtect,
  Citrix NetScaler, Cisco AnyConnect, SonicWall, Check Point, OpenVPN, WireGuard, and RD Web/AVD.
- **Direct remote-management protocols:** Internet-exposed RDP (`3389`), SSH (`22`), Telnet (`23`),
  VNC (`5900`), WinRM (`5985/5986`), Rlogin/Rsh, and X11.
- **IT and infrastructure admin consoles:** Firewall/router/switch web UIs, IPMI/iDRAC/iLO/BMC,
  VMware vCenter/ESXi, Kubernetes API/Dashboard, Docker Daemon (`2375`), Tomcat Manager, Webmin,
  cPanel/Plesk, phpMyAdmin, Grafana, Kibana, Prometheus, Zabbix, and SIEM/EDR/IAM management UIs.

### 3. Databases, storage, file systems, and internal protocols

- **Direct database exposure:** MySQL (`3306`), PostgreSQL (`5432`), MSSQL (`1433`), Oracle
  (`1521`), MongoDB (`27017`), Redis (`6379`), Elasticsearch (`9200`), Memcached (`11211`),
  Cassandra, CouchDB, InfluxDB, and ClickHouse.
- **Public cloud storage:** Publicly readable or writable Azure Blob Storage containers, AWS S3
  buckets, GCP Cloud Storage buckets, and anonymous container registries.
- **File sharing and transfer:** SMB (`445`), NFS/RPCbind (`111/2049`), NetBIOS (`137-139`),
  plaintext or anonymous FTP (`21`), TFTP (`69`), Rsync (`873`), and AFP.
- **Internal directory, network, and messaging protocols:** LDAP/LDAPS (`389/636`), Active
  Directory/Kerberos (`88`), SNMP v1/v2c (`161`), BGP, SIP, Kafka, RabbitMQ, ActiveMQ, MQTT
  (`1883`), and ZooKeeper (`2181`).
- **DDoS amplification vectors:** Open DNS resolvers, NTP `monlist`, Memcached UDP, SSDP, Chargen,
  and open SNMP responders.

### 4. Developer tools, CI/CD, APIs, and default/abandoned pages

- **Exposed DevOps and collaboration tools:** Jenkins, GitLab, GitHub Enterprise, Bitbucket, Jira,
  Confluence, SonarQube, Nexus/Artifactory, ArgoCD, Harbor, Airflow, and Jupyter Notebook.
- **Default installation pages:** Unconfigured IIS, Apache, Nginx, Tomcat, JBoss/WildFly, Spring
  Boot Whitelabel error pages, and "It works!" landing pages indicating forgotten servers.
- **Directory listings and sensitive files:** `Index of /`, `.git/`, `.svn/`, `.env`, `.DS_Store`,
  `phpinfo.php`, `web.config`, `*.bak`, `*.sql`, and exposed backup archives.
- **API documentation and debug endpoints:** Public Swagger/OpenAPI UI, GraphQL
  Playground/Introspection, Spring Boot Actuator (`/env`, `/heapdump`, `/mappings`), `/metrics`,
  and `/debug/pprof`.

### 5. Software vulnerabilities, CVEs, CISA KEV, and end-of-life (EOL) tech

- **CISA KEV matches:** External software or edge appliances matching vulnerabilities with confirmed
  in-the-wild exploitation.
- **High/Critical software CVEs:** Remote code execution (RCE), privilege escalation, authentication
  bypass, SQLi/XSS/SSRF, DoS, and cryptographic flaws, strictly separating confirmed versions from
  `Potential` (version-hidden or backport-uncertain) pre-check signals.
- **CWE Top 25 and OWASP Top 10 mappings:** Alignment to MITRE CWE Top 25 software weaknesses and
  OWASP Top 10 web application risks (broken access control, cryptographic failures, injection,
  insecure design, security misconfiguration, outdated components, auth failures, integrity
  failures, logging gaps, and SSRF).
- **EOL and deprecated stacks:** Unsupported OS/web servers, PHP/Java/.NET/OpenSSL runtimes, CMS
  plugins (WordPress, Drupal, Joomla, jQuery), and vulnerable SSH builds (such as Terrapin).

### 6. Web security configuration, headers, cookies, and privacy (GDPR)

- **Missing or weak HTTP security headers:** `Strict-Transport-Security` (HSTS),
  `Content-Security-Policy` (CSP), `X-Frame-Options`, `X-Content-Type-Options`, `Referrer-Policy`,
  and overly permissive `CORS` (`*`).
- **Cookie and privacy posture:** Missing `Secure`, `HttpOnly`, or `SameSite` flags, and unconsented
  first-party or third-party tracking cookies under GDPR criteria.
- **PII form transport security:** Pages collecting personally identifiable information (PII) over
  plaintext HTTP or degraded SSL certificates.
- **HTTP hygiene and availability anomalies:** Missing HTTP-to-HTTPS redirects, unsafe methods
  (`PUT`, `DELETE`, `TRACE`), verbose `Server`/`X-Powered-By` banners, HTTP `451` legal blocks,
  `5xx` server errors, and browser certificate-warning pages.

### 7. SSL/TLS certificates and cryptographic posture

- **Expiration lifecycle:** Expired certificates and upcoming expirations (30, 60, and 90-day
  windows).
- **Trust and validation failures:** Self-signed certificates, untrusted CAs, CN/SAN hostname
  mismatches, incomplete certificate chains, and revoked certificates.
- **Weak algorithms and protocols:** MD5 or SHA-1 signatures, RSA keys <= 1024 bits, deprecated
  protocols (SSLv2, SSLv3, TLS 1.0, TLS 1.1), and weak cipher suites (RC4, 3DES, NULL, EXPORT,
  POODLE/BEAST/SWEET32/Heartbleed/ROBOT).
- **Certificate and SSH governance:** Excessive wildcard certificates (`*.example.com`),
  inconsistent organization (`O`/`OU`) ownership fields, SSHv1, and weak SSH KEX/cipher/MAC
  algorithms.

### 8. Domain administration, DNS, and email authentication

- **Domain lifecycle and administration:** Expiring domains, fragmented registrars/registrants
  increasing domain-hijacking or domain-shadowing risk.
- **Missing EPP lock codes:** Absence of `clientTransferProhibited`, `clientUpdateProhibited`, or
  `clientDeleteProhibited`.
- **Dangling DNS and subdomain takeover:** CNAME or A records pointing to decommissioned cloud
  endpoints (Azure App Service, Traffic Manager, AWS S3, GitHub Pages, Heroku).
- **DNS misconfigurations:** Allowed Zone Transfer (`AXFR`), missing DNSSEC, lame delegation, single
  nameserver SPOF, and open resolvers.
- **Email spoofing defenses:** Missing or permissive SPF (`+all`), missing or monitor-only DMARC
  (`p=none`), missing DKIM, missing MTA-STS/BIMI, open SMTP relays, and plaintext mail protocols.
- **Brand impersonation:** Typosquatting and lookalike phishing domains.

### 9. Information leakage, exposed secrets, and credential exposure

- **Exposed API keys and cloud secrets:** Cloud credentials, tokens, and tenant identifiers leaked
  in public web pages, JavaScript bundles, or misconfigured endpoints (Azure Client/Tenant IDs,
  GitLab/GitHub, Cloudflare, Terraform Cloud, PagerDuty, Stripe keys).
- **Search-engine OSINT indexing:** Sensitive documents, admin paths, and configuration files
  indexed by public search engines.
- **Internal disclosure:** Leaked RFC1918 IPs, internal hostnames, stack traces, SQL errors, and
  source comments.
- **External credential leaks (Tier 2 threat-intel feed):** Corporate domain accounts appearing in
  publicly reported breach corpora or stealer-log intelligence feeds.

### 10. Cloud misconfigurations (external and hybrid view)

- **Over-permissive network rules:** `0.0.0.0/0` inbound exposure on management or data ports.
- **Anonymous cloud interfaces:** Unauthenticated serverless functions, API gateways, storage
  endpoints, or PaaS management planes.
- **Telemetry blind spots:** Disabled cloud audit/flow logging paired with public ingress.

### 11. Physical devices, IoT, and OT/ICS exposure

- **Network edge appliances:** Internet-exposed routers, switches, firewalls, load balancers, and
  wireless AP management interfaces.
- **Office and physical hardware:** Printers, IP cameras/CCTV/DVR, VoIP endpoints, and NAS devices.
- **OT/ICS and building controls:** Exposed Modbus, BACnet, SCADA/HMI, PLC, Siemens S7, and DNP3.

### 12. IP reputation and evidence of compromise (EoC)

- **Negative IP/domain reputation:** Owned IPs listed on DDoS, botnet, spam, malware distribution,
  or phishing threat-intelligence feeds.
- **Active compromise indicators:** Publicly visible webshells, cryptojacking scripts, website
  defacement, payment skimmers (Magecart-style injected JS), open proxies, and C2 infrastructure
  associations.

## FDAI coverage and rollout priority matrix

| Domain | FDAI 3-tier classification | Detection tier | Current FDAI state | Rollout priority |
|---|---|---|---|---|
| 1. Asset discovery & Shadow IT | Exposure & attack-path risk | T0/T1 | Inside-Out implemented; Outside-In planned | **P0** |
| 2. Remote access, login & VPN | Exposure risk + Pre-check signal | T0/T1 + opt. T2 visual | Entra sign-in & NSG implemented; external probe planned | **P0** |
| 3. DB, storage & internal protocols | Exposure & attack-path risk | T0 | Azure DB/Storage public checks implemented; external port probe planned | **P0** |
| 4. DevOps, API & default pages | Exposure risk + Pre-check signal | T0/T1 + opt. T2 visual | Planned | **P0** |
| 5. Software CVEs, KEV & EOL | Confirmed (exact) / Pre-check (banner) | T0 | Live CISA KEV + MSRC SUG v2.0 implemented; external banner match planned | **P0** |
| 6. Web headers, cookies & GDPR | Exposure risk / Compliance | T0 | Planned | **P1** |
| 7. SSL/TLS & crypto posture | Exposure & attack-path risk | T0 | Azure TLS policy checks implemented; active external TLS probe planned | **P1** |
| 8. Domain, DNS & email security | Exposure & attack-path risk | T0 | Planned | **P1** |
| 9. Secret & OSINT leakage | Exposure risk / Pre-check signal | T0 + Tier 2 API | Code-repo secret scanning implemented; external web/JS secret probe planned | **P1** |
| 10. Cloud misconfigurations | Exposure & attack-path risk | T0 | Multi-subscription ARG & 30 attack paths (`AP-01`..`AP-30`) implemented | **P0 (Active)** |
| 11. Physical, IoT & OT/ICS | Exposure & attack-path risk | T0 + Tier 2 API | Planned via Tier 2 BYOK census connectors | **P2** |
| 12. IP reputation & EoC | Pre-check signal / Confirmed IoC | T0 + Tier 2 API | Entra `verifiedThreatActorIP` implemented; external IP reputation planned | **P2** |

## Related docs

| To learn about | Read |
|---|---|
| Two-tier EASM hybrid architecture and constitutional boundaries | [external-attack-surface-management.md](external-attack-surface-management.md) |
| AI-automated offensive threats, attacker ROI, and defense priorities | [ai-offensive-exposure-defense.md](ai-offensive-exposure-defense.md) |
| Sandboxed visual probing, login/VPN capture, and report automation | [easm-visual-probe-and-reporting.md](easm-visual-probe-and-reporting.md) |
| Implementation status and remaining work | [easm-detection-taxonomy.md (ledger)](../../roadmap-implementation/operations/easm-detection-taxonomy.md) |
| Code security findings and canonical severity model | [code-security-findings.md](code-security-findings.md) |
