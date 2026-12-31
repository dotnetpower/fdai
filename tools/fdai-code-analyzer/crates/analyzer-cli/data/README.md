# Updates of Windows

`windows-updates.json` says which build of Windows, .NET Framework and SQL Server removes each vulnerability. It is
made from the CVE records that Microsoft wrote, and holds nothing from the Microsoft Security Response Center.

Make it again for each release, from the newest `*_all_CVEs_at_midnight.zip.zip` of
<https://github.com/CVEProject/cvelistV5/releases>:

```bash
unzip -j <download>.zip.zip cves.zip
fdai-code-analyzer windows-list cves.zip crates/analyzer-cli/data/windows-updates.json
```

A scan says when the list is older than 45 days.

## Terms

From the [CVE Terms of Use](https://www.cve.org/Legal/TermsOfUse), copyright (C) 1999-2026 The MITRE Corporation:

> CVE Usage: MITRE hereby grants you a perpetual, worldwide, non-exclusive, no-charge, royalty-free, irrevocable
> copyright license to reproduce, prepare derivative works of, publicly display, publicly perform, sublicense, and
> distribute Common Vulnerabilities and Exposures (CVE(R)). Any copy you make for such purposes is authorized provided
> that you reproduce MITRE's copyright designation and this license in any such copy.
