# nsh-table

Reactive data tables for [Native Shell](https://github.com/longbridge/nsh) apps written in Rust.

## Features

- Typed columns shared by the table, filters, and row details
- Multi-column sorting, search, and faceted filters
- Client-side and server-side pagination
- Range selection and cross-page selection by row ID
- Column pinning, resizing, reordering, and visibility
- Optional `serde` support for saving column preferences

## Quick start

Define columns on your own row type. The table reads the rows and writes user changes back to `TableState`.

```rust
use std::net::IpAddr;

use nsh_core::prelude::*;
use nsh_table::{ProcessingMode, ReactiveTable, TableSchema, TableState, col};

#[derive(PartialEq)]
struct Host {
    id: u64,
    name: String,
    ip: IpAddr,
}

fn host_table(rows: ReadSignal<Vec<Host>>, state: Signal<TableState>) -> impl IntoElement {
    let schema = TableSchema::builder(|host: &Host| host.id.to_string())
        .column(col::text("name", "Host", |host: &Host| host.name.clone()))
        .column(col::mono("ip", "IP", |host: &Host| host.ip.to_string()))
        .build();

    ReactiveTable::new(schema, rows, state, ProcessingMode::Client)
        .into_element()
        .flex_1()
}
```

Call `host_table(rows.read_only(), signal(TableState::default()))` once in your NSH component.
Refresh the table with `rows.set(next_hosts)`.

For use without NSH, [`nsh-table-core`](crates/nsh-table-core) has no required dependencies.
See the [runnable example](crates/nsh-table-core/examples/fleet_hosts.rs) and [architecture notes](docs/architecture.md).

## License

Licensed under [MIT](LICENSE-MIT) or [Apache 2.0](LICENSE-APACHE), at your option.
