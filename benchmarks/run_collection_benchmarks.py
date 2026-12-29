#!/usr/bin/env python3
"""Build and compare native Sushi List/Map workloads with optimized Rust."""

from __future__ import annotations

import json
import os
import platform
import shutil
import statistics
import subprocess
import sys
import tempfile
import time
from pathlib import Path

ROOT = Path(__file__).resolve().parent
COMPILER = ROOT.parent / "compiler"
RESULTS = ROOT / "results"
WORKLOADS = ["native_list", "native_map", "native_nested", "native_map_collisions"]
REPEATS = max(5, int(os.environ.get("BENCH_REPEATS", "5")))


def find_tool(env_name: str, candidates: list[str]) -> Path:
    if value := os.environ.get(env_name):
        path = Path(value)
        if path.is_file():
            return path
        raise SystemExit(f"{env_name} does not name a file: {path}")
    for candidate in candidates:
        if "/" in candidate:
            path = Path(candidate)
            if path.is_file():
                return path
        elif found := shutil.which(candidate):
            return Path(found)
    raise SystemExit(f"cannot find {env_name}; tried {candidates}")


def run(command: list[str]) -> subprocess.CompletedProcess[bytes]:
    env = os.environ.copy()
    env["LD_LIBRARY_PATH"] = (
        "/usr/lib/llvm-18/lib:/tmp/opencode/llvmroot/usr/lib/llvm-18/lib:"
        + env.get("LD_LIBRARY_PATH", "")
    )
    result = subprocess.run(command, env=env, capture_output=True)
    if result.returncode:
        raise SystemExit(
            f"command failed ({result.returncode}): {' '.join(command)}\n"
            f"stdout:\n{result.stdout.decode(errors='replace')}\n"
            f"stderr:\n{result.stderr.decode(errors='replace')}"
        )
    return result


def maxrss_kb(binary: Path) -> int:
    code = (
        "import resource, subprocess, sys; "
        "subprocess.run([sys.argv[1]], stdout=subprocess.DEVNULL, check=True); "
        "print(resource.getrusage(resource.RUSAGE_CHILDREN).ru_maxrss)"
    )
    return int(run([sys.executable, "-c", code, str(binary)]).stdout.strip())


def measure(binary: Path) -> list[float]:
    run([str(binary)])  # warmup
    samples = []
    for _ in range(REPEATS):
        start = time.perf_counter_ns()
        run([str(binary)])
        samples.append((time.perf_counter_ns() - start) / 1_000_000)
    return samples


def build_sushi(source: Path, stem: str, sushi: Path, opt: Path, llc: Path, runtime: Path, work: Path):
    started = time.perf_counter_ns()
    ir = run([str(sushi), "emit-ir", str(source)]).stdout.decode()
    ir_path = work / f"{stem}.ll"
    optimized = work / f"{stem}.optimized.ll"
    obj = work / f"{stem}.o"
    binary = work / f"{stem}.bin"
    ir_path.write_text(ir)
    run([str(opt), "-O3", "-S", str(ir_path), "-o", str(optimized)])
    run([str(llc), "-O3", "-filetype=obj", "-relocation-model=pic", "-o", str(obj), str(optimized)])
    run(["cc", str(obj), str(runtime), "-o", str(binary), "-lpthread", "-ldl", "-lm"])
    elapsed_ms = (time.perf_counter_ns() - started) / 1_000_000
    return binary, elapsed_ms, ir, optimized.read_text()


def main() -> None:
    sushi = find_tool("SUSHI_BIN", [str(COMPILER / "target/release/sushi"), str(COMPILER / "target/debug/sushi")])
    opt = find_tool("SUSHI_OPT", ["/tmp/opencode/llvmroot/usr/lib/llvm-18/bin/opt", "/usr/lib/llvm-18/bin/opt", "opt"])
    llc = find_tool("SUSHI_LLC", ["/tmp/opencode/llvmroot/usr/lib/llvm-18/bin/llc", "/usr/lib/llvm-18/bin/llc", "llc"])
    runtime = find_tool("SUSHI_RUNTIME_LIB", [str(COMPILER / "target/release/libsushi_runtime.a"), str(COMPILER / "target/debug/libsushi_runtime.a")])
    rustc = find_tool("RUSTC", ["rustc"])
    RESULTS.mkdir(parents=True, exist_ok=True)
    cpu_model = platform.processor() or "unknown"
    try:
        for line in Path("/proc/cpuinfo").read_text().splitlines():
            if line.lower().startswith("model name"):
                cpu_model = line.split(":", 1)[1].strip()
                break
    except OSError:
        pass
    rows: list[dict[str, object]] = []
    raw: dict[str, object] = {}

    with tempfile.TemporaryDirectory(prefix="sushi-collections-bench-") as temp:
        work = Path(temp)
        for workload in WORKLOADS:
            source = ROOT / "sushi" / f"{workload}.sushi"
            rust_source = ROOT / "rust" / f"{workload}.rs"
            sushi_bin, sushi_compile_ms, _ir, optimized_ir = build_sushi(
                source, workload, sushi, opt, llc, runtime, work
            )
            rust_bin = work / f"{workload}.rust"
            rust_started = time.perf_counter_ns()
            run([str(rustc), "-C", "opt-level=3", "-C", "debuginfo=0", "-o", str(rust_bin), str(rust_source)])
            rust_compile_ms = (time.perf_counter_ns() - rust_started) / 1_000_000
            sushi_output = run([str(sushi_bin)]).stdout
            rust_output = run([str(rust_bin)]).stdout
            if sushi_output != rust_output:
                raise SystemExit(f"{workload}: output mismatch: Sushi={sushi_output!r}, Rust={rust_output!r}")

            sushi_samples = measure(sushi_bin)
            rust_samples = measure(rust_bin)
            sushi_min = min(sushi_samples)
            rust_min = min(rust_samples)
            row = {
                "workload": workload,
                "exact_output": sushi_output.decode().splitlines(),
                "sushi_execution_ms": sushi_samples,
                "rust_execution_ms": rust_samples,
                "sushi_min_ms": sushi_min,
                "sushi_median_ms": statistics.median(sushi_samples),
                "rust_min_ms": rust_min,
                "rust_median_ms": statistics.median(rust_samples),
                "Sushi/Rust_min": sushi_min / rust_min,
                "sushi_compile_ms": sushi_compile_ms,
                "rust_compile_ms": rust_compile_ms,
                "sushi_executable_bytes": sushi_bin.stat().st_size,
                "rust_executable_bytes": rust_bin.stat().st_size,
                "sushi_peak_rss_kb": maxrss_kb(sushi_bin),
                "rust_peak_rss_kb": maxrss_kb(rust_bin),
                "allocation_count": None,
                "allocation_count_note": "not measured; runtime has no allocation-count instrumentation",
                "collection_runtime_call_sites": sum(
                    line.count(f"@{symbol}(")
                    for line in optimized_ir.splitlines()
                    if "call " in line
                    for symbol in ("sushi_list_new", "sushi_list_push", "sushi_map_new", "sushi_map_insert")
                ),
            }
            rows.append(row)
            raw[workload] = row
            (RESULTS / f"{workload}.optimized.ll").write_text(optimized_ir)

    (RESULTS / "native_collections_raw.json").write_text(json.dumps(raw, indent=2) + "\n")
    (RESULTS / "native_collections_environment.txt").write_text(
        "platform=" + platform.platform() + "\n"
        + "machine=" + platform.machine() + "\n"
        + "processor=" + cpu_model + "\n"
        + "sushi_version=workspace 0.1.0, release profile\n"
        + "opt_version=" + run([str(opt), "--version"]).stdout.decode(errors="replace").splitlines()[0] + "\n"
        + "llc_version=" + run([str(llc), "--version"]).stdout.decode(errors="replace").splitlines()[0] + "\n"
        + "rustc_version=" + run([str(rustc), "--version"]).stdout.decode(errors="replace").strip() + "\n"
        + "sushi_pipeline=emit-ir -> opt -O3 -> llc -O3 -filetype=obj -relocation-model=pic -> cc with release runtime\n"
        + "rust_flags=rustc -C opt-level=3 -C debuginfo=0\n"
        + f"repeats={REPEATS}; one warmup per executable\n"
        + "ratio=Sushi elapsed / Rust elapsed; below 1.0 means Sushi is faster\n"
        + "allocation counts=not measured (no reliable existing instrumentation)\n"
    )
    tsv = [
        "workload\tsushi_min_ms\tsushi_median_ms\trust_min_ms\trust_median_ms\tSushi/Rust_min\tsushi_compile_ms\trust_compile_ms\tsushi_bytes\trust_bytes\tsushi_maxrss_kb\trust_maxrss_kb\tcollection_runtime_call_sites"
    ]
    for row in rows:
        tsv.append("\t".join(str(row[key]) for key in (
            "workload", "sushi_min_ms", "sushi_median_ms", "rust_min_ms", "rust_median_ms",
            "Sushi/Rust_min", "sushi_compile_ms", "rust_compile_ms", "sushi_executable_bytes",
            "rust_executable_bytes", "sushi_peak_rss_kb", "rust_peak_rss_kb", "collection_runtime_call_sites"
        )))
    (RESULTS / "native_collections_timings.tsv").write_text("\n".join(tsv) + "\n")
    print((RESULTS / "native_collections_timings.tsv").read_text(), end="")


if __name__ == "__main__":
    main()
