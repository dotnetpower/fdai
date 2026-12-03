/**
 * OWASP Benchmark Project — FDAI Code Security Analyzer SARIF Reader.
 *
 * Drop-in reader for https://github.com/OWASP-Benchmark/BenchmarkUtils
 * Path in BenchmarkUtils:
 *   plugin/src/main/java/org/owasp/benchmarkutils/score/parsers/sarif/FdaiSarifReader.java
 *
 * Parses standard SARIF 2.1.0 output produced by:
 *   fdai-code-analyzer scan --format sarif --max-files 10000 <benchmark-root>
 */
package org.owasp.benchmarkutils.score.parsers.sarif;

import org.owasp.benchmarkutils.score.CweNumber;

public class FdaiSarifReader extends SarifReader {

    public FdaiSarifReader() {
        super("fdai-code-analyzer", false, CweSourceType.TAG);
    }

    @Override
    protected int mapCwe(int cwe) {
        switch (cwe) {
            case 326:
                return CweNumber.WEAK_CRYPTO_ALGO;
            case 328:
                return CweNumber.WEAK_HASH_ALGO;
            case 330:
                return CweNumber.WEAK_RANDOM;
            default:
                return cwe;
        }
    }
}
