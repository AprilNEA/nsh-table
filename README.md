# `nsh-table`

A headless DataTable engine and declarative single-source-of-truth `TableSchema` for the [Native Shell (`longbridge/nsh`)](https://github.com/longbridge/nsh) ecosystem.

## Positioning: Canvas vs. Brain

`nsh-base::DataTable` is the **Canvas**: a high-performance, unstyled 2D virtualized grid responsible for scrolling, layout, fixed columns, keyboard focus, and native cell rendering.

`nsh-table` is the **Brain** sitting cleanly above it:

- **Single-source `TableSchema<T>`** (inspired by OpenStatus `data-table-filters`): declare a typed column once and derive `DataTable` columns, filter UI descriptors, cross-filtered facets, and detail-sheet fields without drift.
- **State vs. Row Processing split** (inspired by TanStack Table v9): `ProcessingMode::Client` handles filtering, cross-filtered facets, multi-column natural sorting, and pagination in memory; `ProcessingMode::Manual` passes server-paged slices straight through with zero wasted work.
- **Schema-evolution-safe column preferences**: persist column order, visibility, and widths across releases while dropping deleted keys, appending new columns, anchoring hidden columns during drag-reorder, enforcing pin zones (`Left -> None -> Right`), and guaranteeing at least one visible column.
- **Domain-ID selection**: multi-row selection, Shift-range selection, and tri-state select-all headers keyed by stable row IDs rather than volatile row indices.
- **Direct `nsh-base::DataTable` bridge**: one call (`bind_data_table`) produces columns, column-major `DataTableRows`, sort state, and row windowing; one helper per `DataTableEvent` syncs user edits back into `TableState`.

## Workspace Layout

| Crate | Purpose | Dependencies |
| --- | --- | --- |
| [`crates/nsh-table-core`](crates/nsh-table-core) | Pure-Rust headless engine (`TableSchema`, preferences, sort, filter/facets, selection, `evaluate`) | Zero required deps (optional `serde`) |
| [`crates/nsh-table`](crates/nsh-table) | Native Shell adapter (`DataTableBinding`, event sync helpers) + full re-export of `nsh-table-core` | `nsh-table-core`, `nsh-base`, `nsh-core` |

See [`docs/architecture.md`](docs/architecture.md) for the three-layer architecture and roadmap.

## Quick Start

### 1. Define a schema once

```rust
use nsh_table::{
    FilterOption, ProcessingMode, StatusTone, TableSchema, TableState, col, evaluate,
};

struct Host {
    id: String,
    hostname: String,
    status: String,
    cpu_pct: Option<f64>,
}

let schema = TableSchema::builder(|h: &Host| h.id.clone())
    .column(col::mono("hostname", "Host", |h: &Host| h.hostname.clone()).pin_left().width(180.0))
    .column(
        col::enum_badge(
            "status",
            "Status",
            vec![
                FilterOption::new("online", "Online"),
                FilterOption::new("degraded", "Degraded"),
                FilterOption::new("offline", "Offline"),
            ],
            |h: &Host| h.status.clone(),
            |s| match s {
                "online" => StatusTone::Success,
                "degraded" => StatusTone::Warning,
                _ => StatusTone::Danger,
            },
        )
        .width(140.0),
    )
    .column(
        col::number("cpu", "CPU", |h: &Host| h.cpu_pct, |v| format!("{v:.1}%"))
            .filter_number_range(Some("%".into()), |h: &Host| h.cpu_pct)
            .width(96.0),
    )
    .build();
```

### 2. Evaluate state and bind to `nsh-base::DataTable`

```rust
use nsh_table::{ProcessingMode, TableState, bind_data_table, evaluate};

let state = TableState {
    columns: schema.default_preferences(),
    ..TableState::default()
};
let snapshot = evaluate(&schema, &hosts, &state, ProcessingMode::Client);
let binding = bind_data_table(&schema, &hosts, &state, &snapshot);

// Inside an NSH Rust component:
// let table = binding.into_element();
```

### 3. Run the example and test suite

```sh
# Fast zero-dependency core tests + runnable walkthrough
cargo test -p nsh-table-core --all-features
cargo run -p nsh-table-core --example fleet_hosts

# Full workspace including the nsh-base::DataTable adapter
cargo test --workspace
cargo test --workspace --features serde
cargo clippy --workspace --all-targets -- -D warnings
```

## Upstream `longbridge/nsh` Compatibility

`nsh-table` builds cleanly against published `nsh-base 0.10` out of the box. Companion upstream canvas improvements are tracked separately in `longbridge/nsh`:

- [longbridge/nsh#7138](https://github.com/longbridge/nsh/pull/7138) — Stop the fixed-column edge at the last row
- [longbridge/nsh#7139](https://github.com/longbridge/nsh/pull/7139) — Flatten line breaks in native cell text
- [longbridge/nsh#7140](https://github.com/longbridge/nsh/pull/7140) (Draft) — Controlled `columnOrder` prop and ref methods (opt in via `--features controlled-column-order` once merged)

## License

Licensed under [Apache-2.0](LICENSE).
