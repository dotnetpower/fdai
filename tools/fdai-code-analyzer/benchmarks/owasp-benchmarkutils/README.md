# OWASP BenchmarkUtils Official Scorecard Kit (`fdai-code-analyzer`)

This directory contains the drop-in SARIF 2.1.0 reader (`FdaiSarifReader.java`) and unit test
(`FdaiSarifReaderTest.java`) for submitting `fdai-code-analyzer` to the official
[OWASP-Benchmark/BenchmarkUtils](https://github.com/OWASP-Benchmark/BenchmarkUtils) scorecard generator.

## Reproducing Vanilla Full-Repository SARIF Scans

1. Build the release binary:

   ```bash
   cd tools/fdai-code-analyzer
   cargo build --release
   ```

2. Run standard `scan --format sarif` against unmodified OWASP Benchmark repositories:

   ```bash
   ./target/release/fdai-code-analyzer scan --format sarif --max-files 10000 --timeout-ms 120000 \
     /path/to/BenchmarkJava > Benchmark_1.2-fdai-code-analyzer-v0.1.0.sarif

   ./target/release/fdai-code-analyzer scan --format sarif --max-files 10000 --timeout-ms 120000 \
     /path/to/BenchmarkPython > Benchmark_0.1-fdai-code-analyzer-v0.1.0.sarif
   ```

3. Score via `OWASP-Benchmark/BenchmarkUtils`:
   - Copy `FdaiSarifReader.java` into `BenchmarkUtils/plugin/src/main/java/org/owasp/benchmarkutils/score/parsers/sarif/`.
   - Copy `FdaiSarifReaderTest.java` into `BenchmarkUtils/plugin/src/test/java/org/owasp/benchmarkutils/score/parsers/sarif/`.
   - Register `new FdaiSarifReader()` in `Reader.allReaders()` inside `BenchmarkUtils`.
   - Place the `.sarif` output in `BenchmarkJava/results/` (or `BenchmarkPython/results/`) and run `./createScorecards.sh`.

4. Or run the multi-suite reproducible script locally:

   ```bash
   python3 scripts/security/run-official-leaderboards.py
   ```
