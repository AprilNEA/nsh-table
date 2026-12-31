"""Recompute or repeat the paired core benchmarks in docs/benchmarks.md."""

import argparse
import csv
import json
import subprocess
import sys
from decimal import ROUND_HALF_UP, Decimal
from pathlib import Path
from statistics import median
from tempfile import TemporaryDirectory

HERE = Path(__file__).resolve().parent
ROOT = HERE.parents[1]
ARCHIVE = ROOT / "docs/benchmarks/0.1.1-vs-0.2.18.csv"
# Pin commits, not mutable refs. v0.1.1 is an annotated tag.
COMMITS = {
    "0.1.1": "7dcc99e85eb05d598d6e1bc51cb73b19fc662d58",
    "0.2.18": "481dc805056cc75e01d25b3c58fe73fdbd142afb",
}
CASES = {
    "plain": "Plain page",
    "filter": "Numeric range filter and bounds",
    "facets": "Eight range filters and facet bounds",
    "unicode": "Unicode search and text filter",
    "sorted": "Numeric sort, one page",
    "two_keys": "Numeric load ascending, natural ID descending",
    "combined": "Search, text and range filters, two-key sort",
    "full_sort": "Numeric sort, all 100,000 rows",
    "manual": "Manual mode, 128 supplied rows",
}
RUNS = {"first": 21, "reversed": 21, "allocations": 3}
HEADER = [
    "workload",
    "run",
    "block",
    "order",
    "calls_per_slot",
    "unit",
    "slot_1",
    "slot_2",
    "slot_3",
    "slot_4",
]


def build_core(work, version, commit):
    source = work / version
    source.mkdir()
    print(f"Building {version} ({commit})", file=sys.stderr)
    try:
        archive = subprocess.check_output(
            ["git", "--no-replace-objects", "archive", "--format=tar", commit], cwd=ROOT
        )
    except subprocess.CalledProcessError as error:
        raise ValueError(
            f"Cannot export {commit}. In a shallow clone, fetch the releases first: "
            "git fetch origin tag v0.1.1 tag v0.2.18"
        ) from error
    subprocess.run(["tar", "-xf", "-"], input=archive, cwd=source, check=True)
    # Separate target directories even if the caller exports CARGO_TARGET_DIR.
    output = subprocess.check_output(
        [
            "cargo",
            "build",
            "--locked",
            "--release",
            "-p",
            "nsh-table-core",
            "--lib",
            "--target-dir",
            str(source / "target"),
            "--message-format=json-render-diagnostics",
        ],
        cwd=source,
        text=True,
    )
    for artifact in map(json.loads, output.splitlines()):
        if (
            artifact["reason"] != "compiler-artifact"
            or artifact["target"]["name"] != "nsh_table_core"
        ):
            continue
        if (
            artifact["features"] != ["default"]
            or artifact["profile"]["opt_level"] != "3"
        ):
            raise ValueError(f"Expected default features and opt-level=3 for {version}")
        for filename in artifact["filenames"]:
            if filename.endswith(".rlib"):
                return filename
    raise ValueError(f"Cargo did not produce an nsh-table-core library for {version}")


def measure(work):
    subprocess.run(["rustc", "--version"], stdout=sys.stderr, check=True)
    old, new = [build_core(work, v, sha) for v, sha in COMMITS.items()]
    compiler = [
        "rustc",
        "--edition=2024",
        "-O",
        "-Dwarnings",
        str(HERE / "queries.rs"),
        "--extern",
        f"base={old}",
        "--extern",
        f"next={new}",
    ]
    clock, meter = work / "clock", work / "meter"
    subprocess.run([*compiler, "-o", clock], check=True)
    subprocess.run([*compiler, "--cfg", 'feature="alloc"', "-o", meter], check=True)
    # Finish both builds before timing. Never instrument the timed executable.
    rows = [HEADER]
    commands = {
        "first": [clock],
        "reversed": [clock, "--reverse"],
        "allocations": [meter],
    }
    for run, command in commands.items():
        print(f"Measuring {run}", file=sys.stderr)
        output = subprocess.check_output(command, text=True)
        unit = "requests" if run == "allocations" else "cpu_ns"
        for i, line in enumerate(output.splitlines()):
            key, order, batch, *values = line.split("\t")
            block = str(i % RUNS[run] + 1)
            rows.append([CASES.get(key), run, block, order, batch, unit, *values])
    return rows


def summarize(rows):
    """Validate the complete schedule before reporting any paired statistics."""
    data = iter(rows)
    if next(data, None) != HEADER:
        raise ValueError("Unexpected CSV header")
    results = {}
    for run, count in RUNS.items():
        allocations = run == "allocations"
        unit = "requests" if allocations else "cpu_ns"
        for key, title in CASES.items():
            calls = (
                1
                if allocations
                else {"plain": 128, "manual": 128, "filter": 4}.get(key, 1)
            )
            a, b = [], []
            for block in range(1, count + 1):
                order = "ABBA" if (block + (run == "reversed")) % 2 else "BAAB"
                expected = [title, run, str(block), order, str(calls), unit]
                row = next(data, [])
                if len(row) != len(HEADER) or row[:6] != expected:
                    raise ValueError(f"Expected block {expected}, got {row[:6]}")
                slots = [int(x) for x in row[6:]]
                if min(slots) <= 0:
                    raise ValueError(
                        f"Nonpositive measurement in {title}, {run}, block {block}"
                    )
                for arm, samples in (("A", a), ("B", b)):
                    total = sum(v for k, v in zip(order, slots) if k == arm)
                    samples.append(Decimal(total) / (2 * calls))
            # Pair within blocks first. The two displayed medians are independent.
            ratio = median(y / x for x, y in zip(a, b))
            results[key, run] = median(a), median(b), 100 * (ratio - 1)
    if next(data, None) is not None:
        raise ValueError("Unexpected rows after the final allocation block")
    return results


def duration(key, ns):
    divisor, unit = (1000, "µs") if key in ("plain", "manual") else (1_000_000, "ms")
    return f"{(ns / divisor).quantize(Decimal('0.001'), rounding=ROUND_HALF_UP)} {unit}"


def percent(change):
    return f"{change.quantize(Decimal('0.01'), rounding=ROUND_HALF_UP)}%".replace(
        "-", "−"
    )


def table(results):
    lines = [
        "| Workload | 0.1.1 | 0.2.18 | Paired change | Reverse-start repeat |",
        "| --- | ---: | ---: | ---: | ---: |",
    ]
    for key, title in CASES.items():
        a, b, change = results[key, "first"]
        repeat = results[key, "reversed"][2]
        lines.append(
            f"| {title} | {duration(key, a)} | {duration(key, b)} | "
            f"{percent(change)} | {percent(repeat)} |"
        )
    return "\n".join(lines)


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    mode = parser.add_mutually_exclusive_group()
    mode.add_argument(
        "--input", type=Path, default=ARCHIVE, help="read a saved measurement CSV"
    )
    mode.add_argument(
        "--run",
        type=Path,
        metavar="CSV",
        help="repeat the experiment and create a new CSV",
    )
    mode.add_argument(
        "--check",
        action="store_true",
        help="compare the archived results to the published table",
    )
    args = parser.parse_args()
    if args.run:
        if args.run.exists() or args.run.is_symlink():
            parser.error(f"Refusing to overwrite {args.run}")
        with TemporaryDirectory(prefix="nsh-table-") as tmp:
            rows = measure(Path(tmp))
        results = summarize(rows)
        args.run.parent.mkdir(parents=True, exist_ok=True)
        with args.run.open("x", newline="", encoding="utf-8") as file:
            csv.writer(file, lineterminator="\n").writerows(rows)
    else:
        with args.input.open(newline="", encoding="utf-8") as file:
            results = summarize(csv.reader(file, strict=True))
    report = table(results)
    if args.check and report not in (ROOT / "docs/benchmarks.md").read_text(
        encoding="utf-8"
    ):
        raise ValueError(
            "The published query table differs from the archived measurements"
        )
    print(report)
    print("\nAllocation and reallocation requests per call (0.1.1 → 0.2.18):")
    for key, title in CASES.items():
        a, b, _ = results[key, "allocations"]
        print(f"- {title}: {a:,} → {b:,}")


if __name__ == "__main__":
    try:
        main()
    except (OSError, ValueError, csv.Error, subprocess.CalledProcessError) as error:
        sys.exit(f"error: {error}")
