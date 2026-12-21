# Architecture

## Three-Layer Separation

`nsh-table` separates tabular UIs into three layers with strict one-way dependencies:

```text
┌─────────────────────────────────────────────────────────────────────────┐
│ Layer 3: Presentation (App `src/ui/` or Community Theme Library)        │
│ FilterChips, SelectionBar, Inspector Sheet, Column Chooser, Narrow Card │
└───────────────────────────────────┬─────────────────────────────────────┘
                                    │ consumes schema, facets, snapshot
┌───────────────────────────────────▼─────────────────────────────────────┐
│ Layer 2: Brain (`nsh-table` / `nsh-table-core`)                         │
│ • TableSchema<T> (single source of truth)                               │
│ • ColumnPreferences (schema-evolution-safe order/visibility/widths)     │
│ • SortingState (single & multi-column + natural_cmp)                    │
│ • FilterState + cross-filtered FacetMap                                 │
│ • RowSelectionState (domain IDs, Shift range, tri-state header)         │
│ • ProcessingMode::Client vs ProcessingMode::Manual                      │
│ • DataTableBinding + event sync helpers for nsh-base::DataTable         │
└───────────────────────────────────┬─────────────────────────────────────┘
                                    │ binds columns, rows, sort, events
┌───────────────────────────────────▼─────────────────────────────────────┐
│ Layer 1: Canvas (`longbridge/nsh` — `nsh-base::DataTable`)              │
│ 2D virtualized grid, native text cells, fixed columns, drag resize/move │
└─────────────────────────────────────────────────────────────────────────┘
```

## Design Lineage

Each subsystem distills a proven idea without copying web/DOM assumptions:

- **OpenStatus `data-table-filters`**: one `TableSchema<T>` drives table columns, filter field descriptors (`filter_fields`), live cross-filtered counts/bounds (`FacetMap`), and detail-sheet projections (`detail_fields`).
- **TanStack Table v9**: table state (`TableState`) is completely decoupled from row processing (`ProcessingMode::Client` vs `ProcessingMode::Manual`), so server-paged tables pay zero client-side sorting or faceting cost.
- **Ant Design Table**: shared `ColumnDefaults`, explicit multi-column sort priorities, and stable row-ID selection that survives re-sorting, filtering, and paging.
- **Fleet Console**: schema-evolution-safe `ColumnPreferences::reconcile` (preserving hidden-column anchors and the `>= 1 visible column` invariant), allocation-free `natural_cmp`, and single-line text flattening (`flatten_single_line`).

## Crate Boundaries

- `crates/nsh-table-core`: Zero UI dependencies. Compiles in under a second and runs anywhere Rust runs (tests, servers, CLIs, WASM, desktop/mobile apps).
- `crates/nsh-table`: Thin adapter over `nsh-base::DataTable` and `nsh-core`. Maps `TableSchema` + `TableState` + `TableSnapshot` into `DataTableBinding` and maps `DataTableEvent` payloads back into `TableState`.

## Roadmap

1. **v0.1 (Current)**: Pure-Rust headless engine (`nsh-table-core`) + `nsh-base::DataTable` adapter (`nsh-table`), compatible with published `nsh-base 0.10`.
2. **v0.2 (Controlled Column Order)**: Enable zero-remount controlled `columnOrder` by default once [longbridge/nsh#7140](https://github.com/longbridge/nsh/pull/7140) lands in a released `nsh-base`.
3. **v0.3 (TSX `nshm` Module)**: Add an optional `#[native_module("nsh-table")]` crate exporting the schema/filter/facet engine to TSX apps via `nsh add github:...` while reusing `nsh-table-core`.
4. **v0.4 (Query Serialization & Recipes)**: URL / query-string serialization for `TableState`, plus unstyled/token-driven reference recipes for Filter Bar, Column Chooser, Selection Bar, and Inspector Sheet.
