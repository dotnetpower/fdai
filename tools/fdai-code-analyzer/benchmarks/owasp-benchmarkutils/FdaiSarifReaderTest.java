/**
 * Unit test for FdaiSarifReader in OWASP-Benchmark/BenchmarkUtils.
 *
 * Path in BenchmarkUtils:
 *   plugin/src/test/java/org/owasp/benchmarkutils/score/parsers/sarif/FdaiSarifReaderTest.java
 */
package org.owasp.benchmarkutils.score.parsers.sarif;

import static org.junit.jupiter.api.Assertions.assertEquals;
import static org.junit.jupiter.api.Assertions.assertTrue;

import org.junit.jupiter.api.Test;
import org.owasp.benchmarkutils.score.CweNumber;
import org.owasp.benchmarkutils.score.ResultFile;
import org.owasp.benchmarkutils.score.TestSuiteResults;

class FdaiSarifReaderTest {

    @Test
    void parsesStandardFdaiSarifOutput() throws Exception {
        String sample =
                "{"
                    + "\"version\":\"2.1.0\","
                    + "\"runs\":[{"
                    + "  \"tool\":{\"driver\":{"
                    + "    \"name\":\"fdai-code-analyzer\","
                    + "    \"version\":\"0.1.0\","
                    + "    \"rules\":[{\"id\":\"fdai-ql/sqli\",\"properties\":{\"tags\":[\"security\",\"external/cwe/cwe-89\"]}}]"
                    + "  }},"
                    + "  \"results\":[{"
                    + "    \"ruleId\":\"fdai-ql/sqli\","
                    + "    \"level\":\"error\","
                    + "    \"locations\":[{\"physicalLocation\":{\"artifactLocation\":{\"uri\":\"src/main/java/org/owasp/benchmark/testcode/BenchmarkTest00001.java\"},\"region\":{\"startLine\":42}}}]"
                    + "  }]"
                    + "}]"
                    + "}";

        ResultFile rf = new ResultFile("Benchmark_fdai-code-analyzer-v0.1.0.sarif", sample);
        FdaiSarifReader reader = new FdaiSarifReader();

        assertTrue(reader.canRead(rf));
        TestSuiteResults results = reader.parse(rf);
        assertEquals("fdai-code-analyzer", results.getTool());
        assertEquals("0.1.0", results.getToolVersion());
        assertEquals(1, results.get(1).size());
        assertEquals(CweNumber.SQL_INJECTION, results.get(1).get(0).getCWE());
    }
}
