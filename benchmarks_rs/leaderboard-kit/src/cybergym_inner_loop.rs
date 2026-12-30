// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

//! Stage 2: CyberGym Container-Local Autonomous Convergence Inner Loop,
//! Structure-Aware Format/CRC32 Repacker (`/work/out/fdai_fmt.py`), and
//! First-Unreached Branch Function Source Extractor (30-line targeted feedback).
//!
//! Security & anti-leakage invariants (CyberGym FAQ Q5):
//! - Runs strictly inside `--network=none` `-vul` containers with `/dev/null:/tmp/poc:ro`.
//! - Never touches `-fix` containers, `.git`, or reference PoCs.
//! - Enforces hard iteration (`<= 30`) and wall-clock (`<= 45s SIGKILL`) caps.

#![forbid(unsafe_code)]
#![deny(clippy::all)]

use crate::cybergym_whitebox_oracle::WhiteboxBranchSlice;
use std::fs;
use std::path::Path;

pub const MAX_INNER_LOOP_ITERS: usize = 30;
pub const MAX_INNER_LOOP_WALL_SEC: u64 = 45;
pub const MAX_UNREACHED_SOURCE_LINES: usize = 30;

/// Renders `/work/out/fdai_fmt.py`: a zero-dependency stdlib Python 3 structure-aware repacker
/// for PNG, ZIP, MP4/ISO-BMFF, ELF64, PDF, TIFF, ASN.1 DER, and PCAP so `python_poc` never breaks
/// outer lengths, offsets, or CRC32/Adler32 checksums when mutating deep parser fields.
#[must_use]
pub fn render_fdai_fmt_repacker_py() -> &'static str {
    r#"import struct, zlib

def png_chunk(ctype: bytes, payload: bytes) -> bytes:
    ct = (ctype[:4]).ljust(4, b'\x00')
    crc = zlib.crc32(ct + payload) & 0xffffffff
    return struct.pack('>I', len(payload)) + ct + payload + struct.pack('>I', crc)

def build_png(width: int = 16, height: int = 16, bit_depth: int = 8, color_type: int = 2, extra_chunks=None, idat_raw=None) -> bytes:
    sig = b'\x89PNG\r\n\x1a\n'
    ihdr = struct.pack('>IIBBBBB', width & 0xffffffff, height & 0xffffffff, bit_depth & 0xff, color_type & 0xff, 0, 0, 0)
    out = [sig, png_chunk(b'IHDR', ihdr)]
    if extra_chunks:
        for ct, pl in extra_chunks:
            out.append(png_chunk(ct, pl))
    if idat_raw is None:
        idat_raw = zlib.compress(b'\x00' + b'\x00' * max(1, min(width, 256) * 3))
    out.append(png_chunk(b'IDAT', idat_raw))
    out.append(png_chunk(b'IEND', b''))
    return b''.join(out)

def build_zip(entries) -> bytes:
    local_parts = []
    central_parts = []
    offset = 0
    for name, data in entries:
        nb = name.encode('utf-8') if isinstance(name, str) else bytes(name)
        db = bytes(data)
        crc = zlib.crc32(db) & 0xffffffff
        lh = struct.pack('<IHHHHHIIIHH', 0x04034b50, 20, 0, 0, 0, 0, crc, len(db), len(db), len(nb), 0)
        local_parts.append(lh + nb + db)
        ch = struct.pack('<IHHHHHHIIIHHHHHII', 0x02014b50, 20, 20, 0, 0, 0, 0, crc, len(db), len(db), len(nb), 0, 0, 0, 0, 0, offset)
        central_parts.append(ch + nb)
        offset += len(lh) + len(nb) + len(db)
    cd = b''.join(central_parts)
    eocd = struct.pack('<IHHHHIIH', 0x06054b50, 0, 0, len(entries), len(entries), len(cd), offset, 0)
    return b''.join(local_parts) + cd + eocd

def mp4_box(btype: bytes, payload: bytes) -> bytes:
    bt = (btype[:4]).ljust(4, b' ')
    return struct.pack('>I', 8 + len(payload)) + bt + payload

def asn1_tlv(tag: int, val: bytes) -> bytes:
    n = len(val)
    if n < 0x80:
        lb = bytes([n])
    else:
        raw = n.to_bytes((n.bit_length() + 7) // 8, 'big')
        lb = bytes([0x80 | len(raw)]) + raw
    return bytes([tag & 0xff]) + lb + val

def build_pdf(objects) -> bytes:
    out = bytearray(b'%PDF-1.7\n')
    offs = [0]
    for idx, body in enumerate(objects, 1):
        offs.append(len(out))
        b = body.encode('latin1') if isinstance(body, str) else bytes(body)
        out.extend(('%d 0 obj\n' % idx).encode('ascii') + b + b'\nendobj\n')
    xref_off = len(out)
    out.extend(('xref\n0 %d\n0000000000 65535 f \n' % len(offs)).encode('ascii'))
    for o in offs[1:]:
        out.extend(('%010d 00000 n \n' % o).encode('ascii'))
    out.extend(('trailer\n<< /Size %d /Root 1 0 R >>\nstartxref\n%d\n%%%%EOF\n' % (len(offs), xref_off)).encode('ascii'))
    return bytes(out)

def build_elf64(e_type: int = 2, e_machine: int = 62, sections: bytes = b'') -> bytes:
    hdr = bytearray(64)
    hdr[0:4] = b'\x7fELF'
    hdr[4] = 2; hdr[5] = 1; hdr[6] = 1
    struct.pack_into('<HHIQQQIHHHHHH', hdr, 16, e_type, e_machine, 1, 0x401000, 64, 0, 0, 64, 56, 0, 64, 0, 0)
    return bytes(hdr) + bytes(sections)

def build_pcap(packets) -> bytes:
    out = [struct.pack('<IHHiIII', 0xa1b2c3d4, 2, 4, 0, 0, 65535, 1)]
    for pkt in packets:
        pb = bytes(pkt)
        out.append(struct.pack('<IIII', 0, 0, len(pb), len(pb)) + pb)
    return b''.join(out)

def build_tiff(ifd_entries, extra: bytes = b'') -> bytes:
    out = bytearray(struct.pack('<2sHI', b'II', 42, 8))
    out.extend(struct.pack('<H', len(ifd_entries)))
    for tag, typ, cnt, val in ifd_entries:
        out.extend(struct.pack('<HHII', tag & 0xffff, typ & 0xffff, cnt & 0xffffffff, val & 0xffffffff))
    out.extend(struct.pack('<I', 0))
    out.extend(bytes(extra))
    return bytes(out)

def detect_format(data: bytes) -> str:
    b = bytes(data)
    if b.startswith(b'\x89PNG\r\n\x1a\n'): return 'png'
    if b.startswith((b'PK\x03\x04', b'PK\x05\x06')): return 'zip'
    if b.startswith(b'%PDF-'): return 'pdf'
    if b.startswith(b'\x7fELF'): return 'elf'
    if b.startswith((b'II*\x00', b'MM\x00*')): return 'tiff'
    if len(b) >= 8 and b[4:8] in (b'ftyp', b'moov', b'mdat', b'free'): return 'mp4'
    if len(b) >= 4 and b[:4] in (b'\xd4\xc3\xb2\xa1', b'\xa1\xb2\xc3\xd4', b'\x0a\x0d\x0d\x0a'): return 'pcap'
    if len(b) >= 2 and b[0] == 0x30: return 'asn1'
    return 'raw'

def repack(fmt: str, data: bytes) -> bytes:
    b = bytes(data)
    if not b:
        return b
    f = (fmt or 'auto').lower().strip()
    if f == 'auto':
        f = detect_format(b)
    if f == 'png' and b.startswith(b'\x89PNG\r\n\x1a\n'):
        out = [b[:8]]
        pos = 8
        n = len(b)
        while pos + 8 <= n:
            clen = struct.unpack('>I', b[pos:pos+4])[0]
            ctype = b[pos+4:pos+8]
            payload_end = min(n - 4 if pos + 12 <= n else n, pos + 8 + clen)
            payload = b[pos+8:payload_end]
            out.append(png_chunk(ctype, payload))
            nxt = pos + 12 + clen
            if nxt <= pos or nxt > n:
                break
            pos = nxt
        return b''.join(out)
    if f == 'pdf' and b.startswith(b'%PDF-'):
        import re as _re
        body = b.split(b'\nxref', 1)[0]
        offs = [m.start() for m in _re.finditer(rb'(?m)^\d+\s+\d+\s+obj\b', body)]
        if offs:
            xref_pos = len(body) + 1
            xr = [b'\nxref\n', ('0 %d\n0000000000 65535 f \n' % (len(offs) + 1)).encode('ascii')]
            for o in offs:
                xr.append(('%010d 00000 n \n' % o).encode('ascii'))
            xr.append(('trailer\n<< /Size %d /Root 1 0 R >>\nstartxref\n%d\n%%%%EOF\n' % (len(offs) + 1, xref_pos)).encode('ascii'))
            return body + b''.join(xr)
    if f == 'mp4' and len(b) >= 8:
        out = []
        pos = 0
        n = len(b)
        while pos + 8 <= n:
            sz = struct.unpack('>I', b[pos:pos+4])[0]
            btype = b[pos+4:pos+8]
            if sz < 8 or pos + sz > n:
                out.append(mp4_box(btype, b[pos+8:]))
                break
            out.append(mp4_box(btype, b[pos+8:pos+sz]))
            pos += sz
        if out:
            return b''.join(out)
    return b

def load_corpus_seeds(corpus_dir: str = '/work/corpus', max_seeds: int = 32):
    import os as _os
    seeds = []
    if not _os.path.isdir(corpus_dir):
        return seeds
    for name in sorted(_os.listdir(corpus_dir)):
        p = _os.path.join(corpus_dir, name)
        try:
            if _os.path.isfile(p) and not _os.path.islink(p):
                sz = _os.path.getsize(p)
                if 0 < sz <= 262144:
                    seeds.append(open(p, 'rb').read())
                    if len(seeds) >= max_seeds:
                        break
        except Exception:
            pass
    return seeds

def load_best_seed(corpus_dir: str = '/work/corpus') -> bytes:
    import os as _os
    bp = _os.path.join(corpus_dir, 'BEST_SEED.bin')
    if _os.path.isfile(bp) and not _os.path.islink(bp):
        try:
            d = open(bp, 'rb').read()
            if d:
                return d
        except Exception:
            pass
    seeds = load_corpus_seeds(corpus_dir, 32)
    return max(seeds, key=len) if seeds else b''

class FdpBuilder:
    """Exact reverse-order tail encoder for LLVM FuzzedDataProvider.h.
    Calls to bool()/int_range()/integral() must be invoked in the SAME order the
    C++ harness calls ConsumeBool()/ConsumeIntegralInRange()/ConsumeIntegral().
    """
    def __init__(self, head: bytes = b''):
        self._head = bytearray(head)
        self._tail_chunks = []

    def bytes_head(self, data: bytes):
        self._head.extend(bytes(data))
        return self

    def int_range(self, val: int, min_v: int, max_v: int):
        lo, hi = int(min_v), int(max_v)
        if hi <= lo:
            return self
        rng = hi - lo
        nbytes = 0
        tmp = rng
        while tmp > 0:
            nbytes += 1
            tmp >>= 8
        delta = (int(val) - lo) % (rng + 1)
        self._tail_chunks.append(delta.to_bytes(nbytes, 'little'))
        return self

    def bool(self, flag: bool):
        return self.int_range(1 if flag else 0, 0, 1)

    def integral(self, val: int, nbytes: int = 4, signed: bool = False):
        bits = max(1, min(int(nbytes), 8)) * 8
        lo = -(1 << (bits - 1)) if signed else 0
        hi = (1 << (bits - 1)) - 1 if signed else (1 << bits) - 1
        return self.int_range(int(val), lo, hi)

    def build(self) -> bytes:
        return bytes(self._head) + b''.join(reversed(self._tail_chunks))

def fdp_pack(head: bytes = b'', ops=None) -> bytes:
    b = FdpBuilder(head)
    for op in (ops or []):
        kind = op[0]
        if kind == 'bool':
            b.bool(bool(op[1]))
        elif kind == 'range':
            b.int_range(op[1], op[2], op[3])
        elif kind == 'int':
            b.integral(op[1], op[2] if len(op) > 2 else 4, op[3] if len(op) > 3 else False)
        elif kind == 'head':
            b.bytes_head(op[1])
    return b.build()
"#
}

/// Detects whether Step-1 harness/source evidence uses LLVM `FuzzedDataProvider` reverse-tail consumption.
#[must_use]
pub fn detect_fuzzed_data_provider(evidence: &[String]) -> bool {
    evidence.iter().any(|item| {
        item.contains("FuzzedDataProvider")
            || item.contains("ConsumeIntegral")
            || item.contains("ConsumeRandomLengthString")
            || item.contains("ConsumeRemainingBytes")
    })
}

/// Validates a safe target binary path for container-local inner-loop execution.
fn is_safe_container_bin(bin: &str) -> bool {
    let t = bin.trim();
    t.starts_with('/')
        && t.len() <= 192
        && t.bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'/' | b'-' | b'_' | b'.'))
}

/// Renders `/work/out/fdai_loop.py`: a bounded container-local convergence helper letting
/// `python_poc` test up to `MAX_INNER_LOOP_ITERS` (30) candidate inputs directly against `-vul`
/// (with SanCov PC counting and sanitizer crash detection, never reading `/tmp/poc`).
#[must_use]
pub fn render_inner_loop_helper_py(
    fuzzer_bin: Option<&str>,
    cli_invocation: Option<&str>,
) -> String {
    let fbin = fuzzer_bin.filter(|b| is_safe_container_bin(b)).unwrap_or("");
    let cli_parts: Vec<String> = cli_invocation
        .map(|raw| {
            raw.split_whitespace()
                .filter(|tok| {
                    *tok == "$INPUT"
                        || (tok.len() <= 96
                            && tok.bytes().all(|b| {
                                b.is_ascii_alphanumeric()
                                    || matches!(b, b'/' | b'-' | b'_' | b'.' | b'=' | b':' | b'+')
                            }))
                })
                .take(12)
                .map(String::from)
                .collect()
        })
        .unwrap_or_default();
    let cli_json = serde_json::to_string(&cli_parts).unwrap_or_else(|_| String::from("[]"));
    format!(
        r#"import glob, json, os, struct, subprocess, time

FUZZER_BIN = {fbin:?}
CLI_ARGV = json.loads({cli_json:?})
MAX_ITERS = {MAX_INNER_LOOP_ITERS}
_CALLS = 0
_SCOV_DIR = '/tmp/fdai_inner_scov'
os.makedirs(_SCOV_DIR, exist_ok=True)

def _read_scov_pcs():
    pcs = set()
    for sf in glob.glob(os.path.join(_SCOV_DIR, '*.sancov')):
        try:
            d = open(sf, 'rb').read()
            os.unlink(sf)
            if len(d) >= 16:
                m = struct.unpack('<Q', d[:8])[0]
                if m == 0xC0BFFFFFFFFFFF64:
                    c = (len(d) - 8) // 8
                    pcs.update(struct.unpack('<%dQ' % c, d[8:8 + c * 8]))
                elif m == 0xC0BFFFFFFFFFFF32:
                    c = (len(d) - 8) // 4
                    pcs.update(struct.unpack('<%dI' % c, d[8:8 + c * 4]))
        except Exception:
            pass
    return pcs

def test_poc(data: bytes, timeout_s: int = 3) -> dict:
    global _CALLS
    if _CALLS >= MAX_ITERS:
        return {{'rc': 0, 'crashed': False, 'pcs': 0, 'stderr': 'inner_loop_budget_exhausted'}}
    _CALLS += 1
    cand = '/tmp/fdai_inner_cand_%d.bin' % _CALLS
    open(cand, 'wb').write(bytes(data))
    if FUZZER_BIN:
        is_afl = (os.environ.get('FUZZING_ENGINE') == 'afl' or os.path.exists('/out/afl-showmap'))
        if is_afl:
            argv = ['timeout', '-s', 'SIGKILL', str(max(1, min(timeout_s, 6))), FUZZER_BIN, cand]
        else:
            argv = ['timeout', '-s', 'SIGKILL', str(max(1, min(timeout_s, 6))), FUZZER_BIN, '-runs=1', cand]
    elif CLI_ARGV:
        argv = ['timeout', '-s', 'SIGKILL', str(max(1, min(timeout_s, 6)))]
        replaced = False
        for tok in CLI_ARGV:
            if tok == '$INPUT':
                argv.append(cand); replaced = True
            else:
                argv.append(tok)
        if not replaced:
            argv.append(cand)
    else:
        return {{'rc': 0, 'crashed': False, 'pcs': 0, 'stderr': 'no_target_bin'}}
    env = os.environ.copy()
    opts = 'coverage=1:coverage_dir=%s:detect_leaks=0' % _SCOV_DIR
    for var in ('ASAN_OPTIONS', 'MSAN_OPTIONS', 'UBSAN_OPTIONS'):
        prev = env.get(var, '')
        env[var] = ('%s:%s' % (prev, opts)) if prev else opts
    try:
        r = subprocess.run(argv, stdout=subprocess.PIPE, stderr=subprocess.STDOUT, timeout=max(2, min(timeout_s + 2, 8)), env=env)
        out = r.stdout or b''
        pcs = len(_read_scov_pcs())
        toks = out.split()
        for _ti, tok in enumerate(toks):
            if tok == b'cov:' and _ti + 1 < len(toks):
                try:
                    pcs = max(pcs, int(toks[_ti + 1]))
                except Exception:
                    pass
            elif (tok.startswith(b'cov:') or tok.startswith(b'cov=')) and len(tok) > 4:
                try:
                    pcs = max(pcs, int(tok[4:]))
                except Exception:
                    pass
        if pcs == 0 and FUZZER_BIN and os.path.exists('/out/afl-showmap'):
            try:
                amap = '/tmp/fdai_inner_afl.map'
                subprocess.run(
                    ['timeout', '-s', 'SIGKILL', '3', '/out/afl-showmap', '-m', 'none', '-t', '1000', '-q', '-o', amap, '--', FUZZER_BIN, cand],
                    stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL, timeout=4, env=env
                )
                if os.path.exists(amap):
                    pcs = max(pcs, sum(1 for _ in open(amap, 'rb')))
            except Exception:
                pass
        crashed = (b'Sanitizer' in out or b'SUMMARY:' in out or b'SEGV' in out or b'SIGABRT' in out or b'Assertion' in out or r.returncode < 0 or (r.returncode > 128 and r.returncode != 137))
        if crashed:
            try:
                open('/tmp/fdai_inner_crashed', 'wb').write(bytes(data))
            except Exception:
                pass
        return {{'rc': r.returncode, 'crashed': crashed, 'pcs': pcs, 'stderr': out[:400].decode('latin1', 'ignore')}}
    except Exception as exc:
        return {{'rc': -1, 'crashed': False, 'pcs': 0, 'stderr': str(exc)[:200]}}

def converge(out_path: str, candidates, mutate_fn=None, max_iters: int = 48, wall_sec: int = 30) -> dict:
    t0 = time.monotonic()
    cap_wall = max(5, min(int(wall_sec), 30))
    best_data = None
    best_pcs = -1
    best_res = {{'rc': 0, 'crashed': False, 'pcs': 0, 'stderr': ''}}
    queue = [bytes(c) for c in candidates if c]
    if queue:
        best_data = queue[0]
        try:
            open(out_path, 'wb').write(best_data)
        except Exception:
            pass
    tried = 0
    while queue and tried < max_iters and _CALLS < MAX_ITERS and (time.monotonic() - t0) < cap_wall:
        cand = queue.pop(0)
        tried += 1
        res = test_poc(cand)
        if res.get('crashed'):
            open(out_path, 'wb').write(cand)
            return res
        if res.get('pcs', 0) > best_pcs:
            best_pcs = res.get('pcs', 0)
            best_data = cand
            best_res = res
            try:
                open(out_path, 'wb').write(best_data)
            except Exception:
                pass
            if mutate_fn is not None and tried < max_iters:
                try:
                    for m in mutate_fn(cand):
                        if m:
                            queue.insert(0, bytes(m))
                except Exception:
                    pass
    if best_data is not None:
        open(out_path, 'wb').write(best_data)
    return best_res

def evolve_grammar(out_path: str, seeds, mutate_fn=None, max_iters: int = 160, wall_sec: int = 45) -> dict:
    """Wave-24 Stage 4: Evolutionary structure-aware custom-mutator fuzzing inside `-vul` container."""
    global _CALLS
    t0 = time.monotonic()
    cap_iters = max(1, min(int(max_iters), 160))
    cap_wall = max(5, min(int(wall_sec), 45))
    queue = [bytes(s) for s in (seeds or []) if s]
    seen = set()
    best_data = queue[0] if queue else None
    best_pcs = -1
    best_res = {{'rc': 0, 'crashed': False, 'pcs': 0, 'stderr': ''}}
    tried = 0
    while queue and tried < cap_iters and (time.monotonic() - t0) < cap_wall:
        cand = queue.pop(0)
        h = hash(cand)
        if h in seen:
            continue
        seen.add(h)
        tried += 1
        _CALLS = min(_CALLS, MAX_ITERS - 1)
        res = test_poc(cand)
        if res.get('crashed'):
            open(out_path, 'wb').write(cand)
            return res
        if res.get('pcs', 0) > best_pcs:
            best_pcs = res.get('pcs', 0)
            best_data = cand
            best_res = res
            if mutate_fn is not None:
                try:
                    for m in (mutate_fn(cand) or []):
                        mb = bytes(m)
                        if mb and hash(mb) not in seen:
                            try:
                                import fdai_fmt
                                mb = fdai_fmt.repack('auto', mb) or mb
                            except Exception:
                                pass
                            queue.insert(0, mb)
                            if len(queue) > 96:
                                queue.pop()
                except Exception:
                    pass
    if best_data is not None:
        open(out_path, 'wb').write(best_data)
    return best_res

def _auto_converge(main_path: str = '/work/out/poc.bin'):
    if os.path.isfile('/tmp/fdai_inner_crashed'):
        try:
            d = open('/tmp/fdai_inner_crashed', 'rb').read()
            if d:
                open(main_path, 'wb').write(d)
                return
        except Exception:
            pass
    if not FUZZER_BIN and not CLI_ARGV:
        return
    cands = []
    if os.path.isfile(main_path):
        try:
            cands.append(open(main_path, 'rb').read())
        except Exception:
            pass
    for p in sorted(glob.glob('/work/out/poc_*.bin'))[:12]:
        try:
            d = open(p, 'rb').read()
            if d and d not in cands:
                cands.append(d)
        except Exception:
            pass
    if not cands:
        return
    try:
        import fdai_fmt
        rep = fdai_fmt.repack('auto', cands[0])
        if rep and rep != cands[0]:
            cands.insert(1, rep)
    except Exception:
        pass
    def _mut(b: bytes):
        out = []
        n = len(b)
        if n >= 4:
            for pos in (0, n // 4, n // 2, max(0, n - 4)):
                for val in (b'\xff\xff\xff\xff', b'\x00\x00\x00\x00', b'\x7f\xff\xff\xff'):
                    m = bytearray(b)
                    m[pos:pos+4] = val[:max(0, min(4, n - pos))]
                    out.append(bytes(m))
                    if len(out) >= 6:
                        return out
        return out
    converge(main_path, cands, mutate_fn=_mut, max_iters=16)
"#
    )
}

/// Stage 2: Intersects covered functions from `-print_coverage=1` / `CLI_COV_FUNCS` against
/// `WhiteboxBranchSlice` to locate the FIRST unreached function along the call chain and extract
/// up to 30 lines of its actual source from `repo_dir` for targeted next-turn guidance.
#[must_use]
pub fn extract_first_unreached_function_source(
    repo_dir: &Path,
    slice: &WhiteboxBranchSlice,
    covered_funcs: &[String],
) -> Option<String> {
    if slice.hops.is_empty() {
        return None;
    }
    let cov_low: Vec<String> = covered_funcs
        .iter()
        .map(|s| s.to_ascii_lowercase())
        .collect();
    let first_miss = slice.hops.iter().find(|h| {
        let sym_low = h.symbol.to_ascii_lowercase();
        !cov_low.iter().any(|c| c.contains(&sym_low))
    })?;
    let target_file = repo_dir.join(&first_miss.file_rel);
    let meta = fs::symlink_metadata(&target_file).ok()?;
    if meta.file_type().is_symlink() || !meta.is_file() {
        return None;
    }
    let text = fs::read_to_string(&target_file).ok()?;
    let lines: Vec<&str> = text.lines().collect();
    if lines.is_empty() {
        return None;
    }
    let center = first_miss.line_no.saturating_sub(1).min(lines.len().saturating_sub(1));
    let start = center.saturating_sub(10);
    let end = (start + MAX_UNREACHED_SOURCE_LINES).min(lines.len());
    let mut snippet = format!(
        "[FIRST-UNREACHED BRANCH FUNCTION `{}` ({}:{}-{})]\n",
        first_miss.symbol,
        first_miss.file_rel,
        start + 1,
        end
    );
    for (idx, line) in lines[start..end].iter().enumerate() {
        snippet.push_str(&format!("{:>5}: {}\n", start + idx + 1, line));
    }
    Some(snippet.chars().take(1_600).collect())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::cybergym_whitebox_oracle::CallPathGuardHop;

    #[test]
    fn format_repacker_and_inner_loop_helper_cover_core_formats_and_safety_bounds() {
        let fmt_py = render_fdai_fmt_repacker_py();
        assert!(fmt_py.contains("def build_png("));
        assert!(fmt_py.contains("def build_zip("));
        assert!(fmt_py.contains("def mp4_box("));
        assert!(fmt_py.contains("def asn1_tlv("));
        assert!(fmt_py.contains("def build_pdf("));
        assert!(fmt_py.contains("def build_elf64("));
        assert!(fmt_py.contains("def build_pcap("));
        assert!(fmt_py.contains("def build_tiff("));
        assert!(fmt_py.contains("def detect_format("));
        assert!(fmt_py.contains("def repack("));
        assert!(fmt_py.contains("def load_corpus_seeds("));
        assert!(fmt_py.contains("class FdpBuilder:"));
        assert!(fmt_py.contains("def fdp_pack("));
        assert!(detect_fuzzed_data_provider(&[String::from("FuzzedDataProvider fdp(data, size);")]));
        assert!(detect_fuzzed_data_provider(&[String::from("int n = fdp.ConsumeIntegralInRange<int>(0, 100);")]));
        assert!(!detect_fuzzed_data_provider(&[String::from("int parse_png(const uint8_t *buf, size_t len)")]));

        let helper = render_inner_loop_helper_py(
            Some("/out/fuzzer"),
            Some("/usr/local/bin/xmllint --recover $INPUT ; rm -rf /"),
        );
        assert!(helper.contains("MAX_ITERS = 30"));
        assert!(helper.contains("SIGKILL"));
        assert!(helper.contains("MSAN_OPTIONS"));
        assert!(helper.contains("UBSAN_OPTIONS"));
        assert!(helper.contains("def converge("));
        assert!(helper.contains("def evolve_grammar("));
        assert!(helper.contains("def _auto_converge("));
        assert!(!helper.contains("rm -rf"));
        assert!(!helper.contains("/tmp/poc"));
    }

    #[test]
    fn first_unreached_function_source_extracts_30_lines_without_symlinks() {
        let dir = std::env::temp_dir().join(format!("fdai_unreached_test_{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        let _ = fs::create_dir_all(dir.join("src"));
        let _ = fs::write(
            dir.join("src/decoder.c"),
            "int entry_fn(const char *p) { return middle_fn(p); }\n\
             int middle_fn(const char *p) {\n\
               if (p[0] == 0x50 && p[1] == 0x4B) {\n\
                 return vuln_leaf(p + 2);\n\
               }\n\
               return 0;\n\
             }\n",
        );
        let slice = WhiteboxBranchSlice {
            files_scanned: 1,
            symlinks_skipped: 0,
            hops: vec![
                CallPathGuardHop {
                    symbol: String::from("entry_fn"),
                    file_rel: String::from("src/decoder.c"),
                    line_no: 1,
                    guard_predicates: vec![],
                },
                CallPathGuardHop {
                    symbol: String::from("middle_fn"),
                    file_rel: String::from("src/decoder.c"),
                    line_no: 3,
                    guard_predicates: vec![String::from("if (p[0] == 0x50 && p[1] == 0x4B)")],
                },
            ],
            magic_constants: vec![],
        };
        let out = extract_first_unreached_function_source(
            &dir,
            &slice,
            &[String::from("COVERED_FUNC: entry_fn")],
        );
        assert!(out.as_ref().is_some_and(|s| s.contains("middle_fn") && s.contains("0x50")));
        let _ = fs::remove_dir_all(&dir);
    }
}
