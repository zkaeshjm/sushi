#!/usr/bin/env python3
"""Build and time equivalent Sushi and Rust algebraic-type benchmarks.

Sushi programs are compiled with the workspace `sushi` driver to textual LLVM IR,
optimized with LLVM 18 `opt -O3`, lowered by `llc -O3`, and linked against the
release runtime static library. Rust programs are built with `rustc -C opt-level=3`.
The two outputs are checked for exact equality before timing. Raw timings, the
environment record and generated-code evidence are written under results/.
"""

from __future__ import annotations

import json
import os
import platform
import resource
import shutil
import statistics
import subprocess
import sys
import tempfile
import time
from pathlib import Path

ROOT = Path(__file__).resolve().parent
REPO = ROOT.parent
COMPILER = REPO / "compiler"
RESULTS = ROOT / "results"
BENCHMARKS = [
    "option",
    "result",
    "variant",
    "pattern",
    "errors",
    "destructors",
    "nested",
    "large_choice",
    "small_choice",
    "box_alloc",
    "recursive",
]
REPEATS = int(os.environ.get("BENCH_REPEATS", "5"))


def find_tool(env_name: str, candidates: list[str]) -> Path:
    if value := os.environ.get(env_name):
        path = Path(value)
        if not path.is_file():
            raise SystemExit(f"{env_name} does not name a file: {path}")
        return path
    for candidate in candidates:
        if "/" in candidate:
            path = Path(candidate)
            if path.is_file():
                return path
        elif found := shutil.which(candidate):
            return Path(found)
    raise SystemExit(f"cannot find tool {env_name}; tried {candidates}")


def run(command: list[str], **kwargs: object) -> subprocess.CompletedProcess[bytes]:
    env = os.environ.copy()
    env["LD_LIBRARY_PATH"] = (
        "/usr/lib/llvm-18/lib:/tmp/opencode/llvmroot/usr/lib/llvm-18/lib:"
        + env.get("LD_LIBRARY_PATH", "")
    )
    result = subprocess.run(command, env=env, capture_output=True, **kwargs)
    if result.returncode != 0:
        raise SystemExit(
            f"command failed: {' '.join(map(str, command))}\n"
            f"stdout:\n{result.stdout.decode(errors='replace')}\n"
            f"stderr:\n{result.stderr.decode(errors='replace')}"
        )
    return result


def tool_version(command: list[str]) -> str:
    result = run(command)
    return result.stdout.decode(errors="replace").strip()


def main() -> int:
    sushi = find_tool(
        "SUSHI_BIN",
        [
            str(COMPILER / "target/release/sushi"),
            str(COMPILER / "target/debug/sushi"),
        ],
    )
    llc = find_tool(
        "SUSHI_LLC",
        [
            "/tmp/opencode/llvmroot/usr/lib/llvm-18/bin/llc",
            "/usr/lib/llvm-18/bin/llc",
            "llc",
        ],
    )
    opt = find_tool(
        "SUSHI_OPT",
        [
            "/tmp/opencode/llvmroot/usr/lib/llvm-18/bin/opt",
            "/usr/lib/llvm-18/bin/opt",
            "opt",
        ],
    )
    runtime = find_tool(
        "SUSHI_RUNTIME_LIB",
        [
            str(COMPILER / "target/release/libsushi_runtime.a"),
            str(COMPILER / "target/debug/libsushi_runtime.a"),
        ],
    )
    rustc = find_tool("RUSTC", ["rustc"])

    RESULTS.mkdir(parents=True, exist_ok=True)
    raw: dict[str, dict[str, object]] = {}
    timing_lines = [
        "benchmark\tsushi_min_ms\tsushi_median_ms" "\t" "rust_min_ms" "\t" "rust_median_ms" "\t" "rust_over_sushi"
        "\t" "sushi_maxrss_kb" "\t" "rust_maxrss_kb"
    ]
    allocation_lines: list[str] = []

    with tempfile.TemporaryDirectory(prefix="sushi-bench-") as temp:
        work = Path(temp)
        for name in BENCHMARKS:
            sushi_source = ROOT / "sushi" / f"{name}.sushi"
            rust_source = ROOT / "rust" / f"{name}.rs"
            sushi_ir = work / f"{name}.ll"
            optimized_ir = work / f"{name}.optimized.ll"
            assembly = work / f"{name}.s"
            object_file = work / f"{name}.o"
            sushi_bin = work / f"{name}.sushi"
            rust_bin = work / f"{name}.rust"

            emitted = run([str(sushi), "emit-ir", str(sushi_source)])
            sushi_ir.write_bytes(emitted.stdout)
            run([str(opt), "-O3", "-S", str(sushi_ir), "-o", str(optimized_ir)])
            run(
                [
                    str(llc),
                    "-O3",
                    "-filetype=obj",
                    "-relocation-model=pic",
                    "-o",
                    str(object_file),
                    str(optimized_ir),
                ]
            )
            run(
                [
                    "cc",
                    str(object_file),
                    str(runtime),
                    "-o",
                    str(sushi_bin),
                    "-lpthread",
                    "-ldl",
                    "-lm",
                ]
            )
            run([str(llc), "-O3", "-filetype=asm", "-o", str(assembly), str(optimized_ir)])
            run(
                [
                    str(rustc),
                    "-C",
                    "opt-level=3",
                    "-C",
                    "debuginfo=0",
                    "-o",
                    str(rust_bin),
                    str(rust_source),
                ]
            )

            optimized_text = optimized_ir.read_text()
            called = sorted(
                {
                    line.split("@", 1)[1].split("(", 1)[0]
                    for line in optimized_text.splitlines()
                    if "call " in line and "@" in line
                }
            )
            allocation_calls = [
                symbol
                for symbol in called
                if any(token in symbol.lower() for token in ("malloc", "calloc", "realloc", "alloc", "new"))
            ]
            allocation_lines.append(
                f"{name}: called symbols = {', '.join(called) if called else '(none)'}; "
                f"allocation-like calls = {', '.join(allocation_calls) if allocation_calls else '(none)'}"
            )

            sushi_output = run([str(sushi_bin)])
            rust_output = run([str(rust_bin)])
            if sushi_output.stdout != rust_output.stdout:
                raise SystemExit(
                    f"{name}: output mismatch\nsushi={sushi_output.stdout!r}\nrust={rust_output.stdout!r}"
                )

            def measure(binary: Path) -> list[float]:
                samples = []
                for _ in range(REPEATS):
                    start = time.perf_counter_ns()
                    subprocess.run(
                        [str(binary)],
                        check=True,
                        stdout=subprocess.DEVNULL,
                        stderr=subprocess.DEVNULL,
                    )
                    samples.append((time.perf_counter_ns() - start) / 1_000_000.0)
                return samples

            def maxrss_kb(binary: Path) -> int:
                # Run the binary in a fresh interpreter child so peak RSS of the
                # benchmark is isolated from compiler/linker children.
                code = (
                    "import resource, subprocess, sys; "
                    "subprocess.run([sys.argv[1]], stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL); "
                    "print(resource.getrusage(resource.RUSAGE_CHILDREN).ru_maxrss)"
                )
                result = run([sys.executable, "-c", code, str(binary)])
                return int(result.stdout.decode().strip())

            subprocess.run([str(sushi_bin)], check=True, stdout=subprocess.DEVNULL)
            sushi_samples = measure(sushi_bin)
            sushi_rss = maxrss_kb(sushi_bin)
            subprocess.run([str(rust_bin)], check=True, stdout=subprocess.DEVNULL)
            rust_samples = measure(rust_bin)
            rust_rss = maxrss_kb(rust_bin)
            sushi_min = min(sushi_samples)
            rust_min = min(rust_samples)
            sushi_median = statistics.median(sushi_samples)
            rust_median = statistics.median(rust_samples)
            raw[name] = {
                "stdout": sushi_output.stdout.decode(errors="replace"),
                "sushi_runs_ms": sushi_samples,
                "rust_runs_ms": rust_samples,
                "sushi_maxrss_kb": sushi_rss,
                "rust_maxrss_kb": rust_rss,
                "called_symbols": called,
                "allocation_like_calls": allocation_calls,
            }
            timing_lines.append(
                f"{name}\t{sushi_min:.3f}\t{sushi_median:.3f}\t{rust_min:.3f}\t"
                f"{rust_median:.3f}\t{rust_min / sushi_min:.2f}\t{sushi_rss}\t{rust_rss}"
            )
            print(
                f"{name:12s} sushi min={sushi_min:8.3f} ms  rust min={rust_min:8.3f} ms  "
                f"rust/sushi={rust_min / sushi_min:.2f}x"
            )

            if name in {"option", "result", "nested", "large_choice", "box_alloc", "recursive"}:
                shutil.copyfile(optimized_ir, RESULTS / f"{name}.optimized.ll")
            if name == "option":
                shutil.copyfile(assembly, RESULTS / "option.s")
            if name == "recursive":
                shutil.copyfile(assembly, RESULTS / "recursive.s")

    timing_lines.append(
        "\nTimes are wall-clock milliseconds for one complete process execution "
        f"(min and median of {REPEATS} runs after one warm-up)."
    )
    (RESULTS / "timings.tsv").write_text("\n".join(timing_lines) + "\n")
    (RESULTS / "raw_results.json").write_text(json.dumps(raw, indent=2) + "\n")
    (RESULTS / "allocation_check.txt").write_text("\n".join(allocation_lines) + "\n")

    uname = platform.uname()
    environment = [
        f"date_utc={time.strftime('%Y-%m-%dT%H:%M:%SZ', time.gmtime())}",
        f"platform={uname.system} {uname.release} {uname.machine}",
        f"cpu={platform.processor()}",
        f"rustc={tool_version([str(rustc), '--version'])}",
        f"llc={tool_version([str(llc), '--version']).splitlines()[0]}",
        f"opt={tool_version([str(opt), '--version']).splitlines()[0]}",
        "sushi_flags=emit-ir -> opt -O3 -> llc -O3 -filetype=obj -relocation-model=pic -> cc",
        f"sushi_runtime={runtime}",
        f"sushi_driver={sushi}",
        "rust_flags=rustc -C opt-level=3 -C debuginfo=0 (system linker defaults)",
        f"repeats={REPEATS}",
        "working_directory_note=run from the repository root or anywhere; paths are resolved from this script",
    ]
    (RESULTS / "environment.txt").write_text("\n".join(environment) + "\n")
    return 0


if __name__ == "__main__":
    sys.exit(main())
