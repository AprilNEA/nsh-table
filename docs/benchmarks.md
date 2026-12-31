# Benchmarks

## Query evaluation: 0.1.1 → 0.2.18

On 100,000 rows, a two-key sort returning 25 rows took **1.086 ms** of CPU time in 0.2.18, down from **46.700 ms** in 0.1.1. With search and two filters added, the same sort and page size took **8.034 ms**, down from **16.537 ms**. For a window of 128 rows already selected by a server, median CPU time was unchanged.

These results measure `nsh_table_core::evaluate` on one machine and a fixed dataset. They exclude network requests, NSH binding, layout and painting. A negative change means less process CPU time, not a corresponding increase in frame rate.

| Workload | 0.1.1 | 0.2.18 | Paired change | Reverse-start repeat |
| --- | ---: | ---: | ---: | ---: |
| Plain page | 194.688 µs | 0.355 µs | −99.82% | −99.81% |
| Numeric range filter and bounds | 1.223 ms | 0.521 ms | −57.11% | −59.06% |
| Eight range filters and facet bounds | 74.457 ms | 3.901 ms | −94.73% | −94.85% |
| Unicode search and text filter | 10.695 ms | 7.902 ms | −26.33% | −26.70% |
| Numeric sort, one page | 7.014 ms | 0.917 ms | −86.92% | −86.82% |
| Numeric load ascending, natural ID descending | 46.700 ms | 1.086 ms | −97.66% | −97.46% |
| Search, text and range filters, two-key sort | 16.537 ms | 8.034 ms | −51.38% | −51.45% |
| Numeric sort, all 100,000 rows | 8.500 ms | 3.556 ms | −58.03% | −57.83% |
| Manual mode, 128 supplied rows | 1.379 µs | 1.379 µs | 0.00% | 0.00% |

### What matters for your table

- **A small page can avoid building most IDs.** Without search, filters, sorting or facets, the core builds indices and IDs only for the requested page. Search still scans the input to count all matches.
- **Ties affect sorting cost.** In 0.2.18 the core examines the second key only for tied groups that intersect the page. This dataset has 101 distinct load values. Larger groups can require more work. A separate run counted 2,476,372 successful allocations and reallocations per two-key query in 0.1.1 versus 1,022 in 0.2.18. These counts do not measure bytes or peak memory.
- **Manual mode starts with a window, not the full dataset.** This control measures snapshot construction, not the server query or an update to a mounted grid.

### How the comparison was run

On 2026-12-30, one process ran both builds of `nsh-table-core`: `v0.1.1` (`7dcc99e`) and `v0.2.18` (`481dc80`). Both used Rust 1.100.1, default features and `opt-level=3` on an Apple M5 Max running macOS 26.7.1. Timing included evaluating and dropping each snapshot. Setup and checks of row IDs, source indices, counts, offsets and facets were outside the timed region.

The first seven workloads return the middle page, 25 rows at a time. Row `i` has a decimal string ID and a load of `(i * 37) % 101`. Every tenth label contains `École` and `Prod`. The combined query searched for `ÉCOLE`, filtered the label by `PROD` and kept loads from 40 through 60 inclusive. That left 2,079 matches before sorting. The manual window starts at offset 32 in a logical set of 100,000 rows.

Each run used 21 blocks per workload, alternating `ABBA` and `BAAB` (A = 0.1.1, B = 0.2.18). The repeat reversed the starting order. All eight client workloads were faster in every block of both runs on this input.

The [paired measurements (CSV)](benchmarks/0.1.1-vs-0.2.18.csv) contain one block per row. The four slots follow `order` and record total CPU nanoseconds or allocation requests. For each version, divide the sum of its two slots by `2 × calls_per_slot` to get the per-call value. The time columns show first-run medians. Each change is `100 × (median(B / A) − 1)` across paired blocks, not the ratio of the displayed medians. The allocation run used three blocks per workload.

### Check the numbers or repeat the experiment

From the workspace root, use Python 3.9 or later to recompute the table from the checked-in CSV. The [comparison tool](../scripts/benchmarks/compare.py) checks the block order, batch sizes, units and sample counts, then compares the result with the table above. This needs no network, Rust build or third-party Python packages.

```sh
python3 scripts/benchmarks/compare.py --check
```

To collect new measurements, use a Git clone containing both release commits, `tar`, Cargo and a current stable Rust toolchain. The [process CPU clock](../scripts/benchmarks/meter.rs) targets macOS and 64-bit Linux on x86-64 or AArch64. The published measurements are from macOS. In a shallow clone, fetch the missing commits with `git fetch origin tag v0.1.1 tag v0.2.18`. Cargo may need network access on the first build.

```sh
python3 scripts/benchmarks/compare.py --run target/paired.csv
python3 scripts/benchmarks/compare.py --input target/paired.csv
```

`--run` exports the two pinned commits to temporary directories without switching branches. It builds each core with its lockfile, then links both versions into the [same Rust driver](../scripts/benchmarks/queries.rs). The driver checks each result against a reference before timing. A separate executable counts allocations.

Use a new output filename for each run; existing files are never replaced. `--input` summarizes a saved run without building anything. Compare results within the same run: the machine, compiler and system load can all affect the times.

## Column visibility: 0.2.17 → 0.2.18

A [separate check of column preferences](https://github.com/AprilNEA/nsh-table/releases/tag/v0.2.18) timed hiding and restoring the last column, not redrawing the grid. With all 1,024 columns visible, CPU time fell from **48.695 µs to 0.188 µs**. With only the last two visible, the check still scanned the entire order and the same operation took **2.98% longer** (6.71% on repeat).

On a 13-column layout, refusing to hide the only visible key took 8.13% longer (9.91% on repeat). This check prevents duplicate entries for one key from hiding every remaining column.

## Benchmark a single checkout

From the workspace root, run the suites separately on the same machine and toolchain:

```sh
cargo bench --locked -p nsh-table-core --bench workflows
cargo bench --locked -p nsh-table --bench binding
```

`workflows` exercises core operations, including queries at 10,000 and 100,000 rows. `binding` measures one-shot projection into NSH after evaluation, including a hidden column, and column registration with no rows. It does not measure scrolling or updates to a mounted grid.

Both commands report **elapsed-time medians of 11 samples for the checked-out version**. They do not run the historical two-version CPU harness, count allocations or reproduce the combined query above. For a release comparison, hold the workload, compiler and feature flags fixed and verify the same result before comparing times.
