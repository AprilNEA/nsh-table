# nsh-table

Reactive data tables for [Native Shell](https://github.com/longbridge/nsh) apps in Rust. Define columns on your own row type and keep the data in your application.

[NSH API](https://docs.rs/nsh-table/) · [Pure Rust API](https://docs.rs/nsh-table-core/) · [Examples](https://github.com/AprilNEA/nsh-table/blob/master/docs/architecture.md) · [Benchmarks](https://github.com/AprilNEA/nsh-table/blob/master/docs/benchmarks.md)

## Features

- Typed columns, custom cells, and row details
- Search, faceted filters, and multi-column sorting
- Local pagination, server windows, and selection by row ID
- Column layout and saved views with optional `serde`
- Grouping, aggregation, and expandable trees
- Validated batch edits

## Quick start

For NSH 0.11.1, run `cargo add nsh-table@0.2.18`. Keep all NSH crates on the same version. For NSH 0.10.1, stay on `nsh-table` 0.1.1. The adapter re-exports the core API, so you only need one table dependency.

```rust
use nsh_core::prelude::*;
use nsh_table::{ProcessingMode, ReactiveTable, TableSchema, TableState, col};

#[derive(PartialEq)]
struct Host {
    id: u64,
    name: String,
}

fn host_table(rows: ReadSignal<Vec<Host>>, state: Signal<TableState>) -> impl IntoElement {
    let schema = TableSchema::builder(|h: &Host| h.id.to_string())
        .column(col::text("name", "Host", |h: &Host| h.name.clone()))
        .build();

    ReactiveTable::new(schema, rows, state, ProcessingMode::Client)
        .into_element()
        .flex_1()
}
```

Call `host_table(rows.read_only(), signal(TableState::default()))` once in your component. Refresh with `rows.set(next_hosts)`. Keep IDs stable across updates, even if names change.

**Without NSH:** run `cargo add nsh-table-core@0.2.18`. The core has no required dependencies. Start with the [headless example](https://github.com/AprilNEA/nsh-table/blob/master/crates/nsh-table-core/examples/fleet_hosts.rs).

### Live column order

The mounted grid follows `state.columns.order` and writes native moves back by key, including hidden columns. Restore a saved view or reset the order without remounting the table. See [column order compatibility](docs/architecture.md#column-order-compatibility).

### Custom cells by column

Use `table.render_column("health", render_health)` for a status badge or an action. Other columns keep their native text path unless you also set `render_cell` on the table. Neither rendering nor live ordering needs a Cargo feature. See [column rendering](docs/architecture.md#column-rendering) for fallback rules.

## Performance on 100,000 rows

Each query returns a 25-row page from the middle of the results. The table shows median process CPU time per `evaluate` call on an Apple M5 Max, not UI latency or frame rate.

| Workload | 0.1.1 | 0.2.18 | CPU time reduction |
| --- | ---: | ---: | ---: |
| Plain page | 194.688 µs | 0.355 µs | 99.82% |
| Two-key sort | 46.700 ms | 1.086 ms | 97.66% |
| Eight range filters and facets | 74.457 ms | 3.901 ms | 94.73% |
| Search, two filters and two-key sort | 16.537 ms | 8.034 ms | 51.38% |

Median CPU time was unchanged for a 128-row server window. Reductions use paired runs, not the ratio of the displayed medians. See the [full results, trade-offs and reproduction steps](https://github.com/AprilNEA/nsh-table/blob/master/docs/benchmarks.md).

## Try it locally

From a checkout, run the [NSH workflow](https://github.com/AprilNEA/nsh-table/blob/master/crates/nsh-table/examples/fleet_workflow.rs) or the pure Rust example:

```sh
cargo run -p nsh-table --example fleet_workflow
cargo run -p nsh-table-core --example fleet_hosts
```

## License

Licensed under [MIT](https://github.com/AprilNEA/nsh-table/blob/master/LICENSE-MIT) or [Apache 2.0](https://github.com/AprilNEA/nsh-table/blob/master/LICENSE-APACHE), at your option.
