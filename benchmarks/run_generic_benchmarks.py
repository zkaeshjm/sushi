#!/usr/bin/env python3
"""Build and time generic Sushi workloads against concrete Sushi and Rust.

Each workload is compiled three ways:

* generic Sushi (functions, structures and choices instantiated by the
  monomorphization phase),
* handwritten concrete Sushi (the same algorithm with type parameters removed),
* generic Rust (native monomorphization in rustc).

Sushi programs use `sushi emit-ir` -> LLVM 18 `opt -O3` -> `llc -O3` -> `cc`
with the release runtime static library, matching `run_benchmarks.py`. Rust
programs use `rustc -C opt-level=3 -C debuginfo=0`. Outputs are checked for
exact equality before timing. Results, executable sizes and IR observations
are written under results/.
"""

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
REPO = ROOT.parent
COMPILER = REPO / "compiler"
RESULTS = ROOT / "results"
WORKLOADS = ["generic_ops", "generic_tree"]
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


def called_symbols(ir_text: str) -> list[str]:
    return sorted(
        {
            line.split("@", 1)[1].split("(", 1)[0]
            for line in ir_text.splitlines()
            if "call " in line and "@" in line
        }
    )


def allocation_like(symbols: list[str]) -> list[str]:
    return [
        symbol
        for symbol in symbols
        if any(token in symbol.lower() for token in ("malloc", "calloc", "realloc", "alloc", "new"))
    ]


def defined_functions(ir_text: str) -> list[str]:
    symbols = []
    for line in ir_text.splitlines():
        if line.startswith("define ") and "@" in line:
            symbol = line.split("@", 1)[1].split("(", 1)[0]
            symbols.append(symbol)
    return sorted(symbols)


def maxrss_kb(binary: Path) -> int:
    code = (
        "import resource, subprocess, sys; "
        "subprocess.run([sys.argv[1]], stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL); "
        "print(resource.getrusage(resource.RUSAGE_CHILDREN).ru_maxrss)"
    )
    result = run([sys.executable, "-c", code, str(binary)])
    return int(result.stdout.decode().strip())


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
        "workload\tgeneric_sushi_min_ms\tgeneric_sushi_median_ms\t"
        "concrete_sushi_min_ms\tconcrete_sushi_median_ms\t"
        "rust_min_ms\trust_median_ms\t"
        "concrete_sushi_over_generic_sushi\trust_over_generic_sushi\t"
        "generic_sushi_maxrss_kb\tconcrete_sushi_maxrss_kb\trust_maxrss_kb\t"
        "generic_sushi_bytes\tconcrete_sushi_bytes\trust_bytes"
    ]
    allocation_lines: list[str] = []
    observation_lines: list[str] = []

    with tempfile.TemporaryDirectory(prefix="sushi-generic-bench-") as temp:
        work = Path(temp)

        def build_sushi(source: Path, stem: str) -> tuple[Path, str, str, str]:
            ir_path = work / f"{stem}.ll"
            optimized_ir = work / f"{stem}.optimized.ll"
            assembly = work / f"{stem}.s"
            object_file = work / f"{stem}.o"
            binary = work / f"{stem}.bin"
            emitted = run([str(sushi), "emit-ir", str(source)])
            ir_path.write_bytes(emitted.stdout)
            run([str(opt), "-O3", "-S", str(ir_path), "-o", str(optimized_ir)])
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
                    str(binary),
                    "-lpthread",
                    "-ldl",
                    "-lm",
                ]
            )
            run([str(llc), "-O3", "-filetype=asm", "-o", str(assembly), str(optimized_ir)])
            return (
                binary,
                ir_path.read_text(),
                optimized_ir.read_text(),
                assembly.read_text(),
            )

        for name in WORKLOADS:
            generic_source = ROOT / "sushi" / f"{name}.sushi"
            concrete_source = ROOT / "sushi" / f"concrete_{name.removeprefix('generic_')}.sushi"
            rust_source = ROOT / "rust" / f"{name}.rs"

            generic_bin, generic_ir, generic_opt, generic_asm = build_sushi(
                generic_source, f"{name}_generic"
            )
            concrete_bin, concrete_ir, _concrete_opt, _concrete_asm = build_sushi(
                concrete_source, f"{name}_concrete"
            )
            rust_bin = work / f"{name}.rust"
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

            outputs = {
                "generic_sushi": run([str(generic_bin)]).stdout,
                "concrete_sushi": run([str(concrete_bin)]).stdout,
                "rust": run([str(rust_bin)]).stdout,
            }
            if len(set(outputs.values())) != 1:
                raise SystemExit(
                    f"{name}: output mismatch\n"
                    + "\n".join(f"{key}={value!r}" for key, value in outputs.items())
                )

            sizes = {
                "generic_sushi": generic_bin.stat().st_size,
                "concrete_sushi": concrete_bin.stat().st_size,
                "rust": rust_bin.stat().st_size,
            }

            called = called_symbols(generic_opt)
            allocation = allocation_like(called)
            generic_instances_before = sorted(
                symbol
                for symbol in defined_functions(generic_ir)
                if "sushi__mono" in symbol
            )
            generic_instances_after = sorted(
                symbol
                for symbol in defined_functions(generic_opt)
                if "sushi__mono" in symbol
            )
            concrete_called = called_symbols(_concrete_opt)
            concrete_allocation = allocation_like(concrete_called)
            rust_opt_assembly = work / f"{name}.rust.s"
            run(
                [
                    str(rustc),
                    "-C",
                    "opt-level=3",
                    "-C",
                    "debuginfo=0",
                    "--emit=asm",
                    "-o",
                    str(rust_opt_assembly),
                    str(rust_source),
                ]
            )
            rust_asm = rust_opt_assembly.read_text()
            rust_called_set = set()
            for line in rust_asm.splitlines():
                stripped = line.strip()
                if not stripped.startswith("call"):
                    continue
                target = stripped.split()[-1].lstrip("*").split("@", 1)[0]
                if target and not target.startswith("%") and not target[0].isdigit():
                    rust_called_set.add(target)
            rust_called = sorted(rust_called_set)
            rust_allocation = allocation_like(rust_called)

            # Per-variant measurements.
            results: dict[str, dict[str, object]] = {}
            binaries = {
                "generic_sushi": generic_bin,
                "concrete_sushi": concrete_bin,
                "rust": rust_bin,
            }
            for variant, binary in binaries.items():
                subprocess.run([str(binary)], check=True, stdout=subprocess.DEVNULL)
                samples = measure(binary)
                rss = maxrss_kb(binary)
                results[variant] = {
                    "runs_ms": samples,
                    "min_ms": min(samples),
                    "median_ms": statistics.median(samples),
                    "maxrss_kb": rss,
                    "binary_bytes": sizes[variant],
                }

            allocation_lines.append(
                f"{name}: generic_sushi allocation-like calls = "
                f"{', '.join(allocation) if allocation else '(none)'}; "
                f"concrete_sushi allocation-like calls = "
                f"{', '.join(concrete_allocation) if concrete_allocation else '(none)'}; "
                f"rust assembly allocation-like calls = "
                f"{', '.join(rust_allocation) if rust_allocation else '(none)'}"
            )
            observation_lines.append(
                f"=== {name} ===\n"
                f"generic_sushi monomorphized definitions pre-opt ({len(generic_instances_before)}): "
                f"{', '.join(generic_instances_before) if generic_instances_before else '(none)'}\n"
                f"generic_sushi monomorphized definitions post-opt ({len(generic_instances_after)}): "
                f"{', '.join(generic_instances_after) if generic_instances_after else '(none)'}\n"
                f"generic_sushi called symbols post-opt: "
                f"{', '.join(called) if called else '(none)'}\n"
                f"concrete_sushi called symbols post-opt: "
                f"{', '.join(concrete_called) if concrete_called else '(none)'}\n"
                f"rust assembly called symbols: "
                f"{', '.join(rust_called) if rust_called else '(none)'}\n"
                f"generic_sushi bytes={sizes['generic_sushi']} "
                f"concrete_sushi bytes={sizes['concrete_sushi']} rust bytes={sizes['rust']}\n"
            )

            raw[name] = {
                "stdout": outputs["generic_sushi"].decode(errors="replace"),
                "variants": results,
                "sizes_bytes": sizes,
                "generic_instances_before_opt": generic_instances_before,
                "generic_instances_after_opt": generic_instances_after,
                "generic_called_symbols": called,
                "generic_allocation_like_calls": allocation,
                "concrete_called_symbols": concrete_called,
                "concrete_allocation_like_calls": concrete_allocation,
                "rust_called_symbols": rust_called,
                "rust_allocation_like_calls": rust_allocation,
                "rust_asm_bytes": len(rust_asm.encode()),
            }

            g = results["generic_sushi"]
            c = results["concrete_sushi"]
            r = results["rust"]
            timing_lines.append(
                f"{name}\t{g['min_ms']:.3f}\t{g['median_ms']:.3f}\t"
                f"{c['min_ms']:.3f}\t{c['median_ms']:.3f}\t"
                f"{r['min_ms']:.3f}\t{r['median_ms']:.3f}\t"
                f"{c['min_ms'] / g['min_ms']:.2f}\t{r['min_ms'] / g['min_ms']:.2f}\t"
                f"{g['maxrss_kb']}\t{c['maxrss_kb']}\t{r['maxrss_kb']}\t"
                f"{sizes['generic_sushi']}\t{sizes['concrete_sushi']}\t{sizes['rust']}"
            )
            print(
                f"{name:12s} generic min={g['min_ms']:8.3f} ms  "
                f"concrete min={c['min_ms']:8.3f} ms  rust min={r['min_ms']:8.3f} ms  "
                f"concrete/generic={c['min_ms'] / g['min_ms']:.2f}x  "
                f"rust/generic={r['min_ms'] / g['min_ms']:.2f}x"
            )
            shutil.copyfile(work / f"{name}_generic.optimized.ll", RESULTS / f"{name}.optimized.ll")
            shutil.copyfile(work / f"{name}_generic.s", RESULTS / f"{name}.s")

    timing_lines.append(
        "\nTimes are wall-clock milliseconds for one complete process execution "
        f"(min and median of {REPEATS} runs after one warm-up). "
        "Ratios are numerator/denominator: concrete_sushi_over_generic_sushi = "
        "concrete_min / generic_min, rust_over_generic_sushi = rust_min / generic_min."
    )
    (RESULTS / "generic_timings.tsv").write_text("\n".join(timing_lines) + "\n")
    (RESULTS / "generic_raw_results.json").write_text(json.dumps(raw, indent=2) + "\n")
    (RESULTS / "generic_allocation_check.txt").write_text("\n".join(allocation_lines) + "\n")
    (RESULTS / "generic_ir_observations.txt").write_text("\n".join(observation_lines) + "\n")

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
        "generic_instances=generic functions/structures/choices are monomorphized per concrete type by sushi-mono",
        "sushi_binary_sizes=unstripped linked executable bytes after the pipeline above",
        "working_directory_note=run from the repository root or anywhere; paths are resolved from this script",
    ]
    (RESULTS / "generic_environment.txt").write_text("\n".join(environment) + "\n")
    return 0


if __name__ == "__main__":
    sys.exit(main())
