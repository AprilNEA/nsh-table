# nsh-table

Reactive data tables for [Native Shell](https://github.com/longbridge/nsh) apps in Rust. Define columns on your own row type and keep the data in your application.

[NSH API](https://docs.rs/nsh-table/) · [Pure Rust API](https://docs.rs/nsh-table-core/) · [Examples](https://github.com/AprilNEA/nsh-table/blob/master/docs/architecture.md)

## Features

- Typed columns, custom cells, and row details
- Search, faceted filters, and multi-column sorting
- Local pagination, server windows, and selection by row ID
- Column layout and saved views with optional `serde`
- Grouping, aggregation, and expandable trees
- Validated batch edits

## Quick start

In a Rust NSH app, run `cargo add nsh-table@0.1.1`. The adapter re-exports the core API, so you only need one table dependency.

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

**Without NSH:** run `cargo add nsh-table-core@0.1.1`. The core has no required dependencies. Start with the [headless example](https://github.com/AprilNEA/nsh-table/blob/master/crates/nsh-table-core/examples/fleet_hosts.rs).

### Live column order

The optional `controlled-column-order` feature synchronizes saved order and native drag writeback through the `DataTable::columns` key sequence, not a separate order prop. Default and feature-enabled builds are compatible with NSH 0.10.1, but that release only applies saved order at mount. Live reorder/reset requires a build containing the merged [longbridge/nsh#7140](https://github.com/longbridge/nsh/pull/7140) and the header refresh fix in [longbridge/nsh#7217](https://github.com/longbridge/nsh/pull/7217). See [column order compatibility](docs/architecture.md#column-order-compatibility) for hidden-column behavior and regression commands.

## Try it locally

From a checkout, run the [NSH workflow](https://github.com/AprilNEA/nsh-table/blob/master/crates/nsh-table/examples/fleet_workflow.rs) or the pure Rust example:

```sh
cargo run -p nsh-table --example fleet_workflow
cargo run -p nsh-table-core --example fleet_hosts
```

## License

Licensed under [MIT](https://github.com/AprilNEA/nsh-table/blob/master/LICENSE-MIT) or [Apache 2.0](https://github.com/AprilNEA/nsh-table/blob/master/LICENSE-APACHE), at your option.
