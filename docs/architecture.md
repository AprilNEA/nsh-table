# Architecture

## Rust API design

Start with the call site in a Rust application. A caller should be able to tell from the signature what the table borrows, what it owns, and what it can change.

- **Use the application's row type.** `TableSchema<T>` takes accessors over `&T`. Each `ColumnDef<T>` describes a column, its filters, and its detail field. The caller does not need a second row model.
- **Borrow inputs for queries.** `evaluate` takes a schema, a row slice, and table state by reference. Its `TableSnapshot` contains indices and stable IDs, not copies of the rows. Use indices to read the current slice and IDs to preserve selection across queries.
- **Make processing explicit.** `ProcessingMode::Client` filters, sorts, and paginates locally. `ProcessingMode::Manual { total_rows, data_start }` preserves the server's order and describes which rows are loaded.
- **Keep mutation visible.** `ReactiveTable` reads a `ReadSignal<Vec<T>>` and updates a `Signal<TableState>`. The application owns both signals and decides when to fetch data or save preferences.

## Crate boundaries

`nsh-table-core` implements the schema, queries, selection, and column preferences without UI dependencies. The optional `serde` feature supports serialization.

`nsh-table` re-exports the core and connects it to the [native DataTable](https://nsh.dev/elements/data-table.md). Use `ReactiveTable` for a mounted table or `bind_data_table` for a single snapshot. The NSH engine and test driver are dev-dependencies only. The application supplies styling, filter controls, and detail views.

## What updates a mounted table?

Build the table once. The schema stays fixed for the lifetime of the binding. Pass an `Rc<TableSchema<T>>` when other UI also needs to read filter fields or row details.

- **Query:** only rows, filters, sorting, pagination, and processing mode affect the row model. Selection and layout edits do not repeat the query or format cells. Native data also observes the rows directly because cell text can change without IDs or order changing.
- **Selection:** the native table owns keyboard focus and single-row navigation. A click or Enter calls `on_activate` with the current row ID. Cmd/Ctrl and Shift update multi-selection. `TableView::toggle_all_visible` changes the loaded page without clearing off-page selections. Presses on unloaded rows do nothing.
- **Layout:** the native grid owns an active drag. The adapter records widths without replacing column definitions on each drag step, which would cancel the gesture. Visibility changes refresh the definitions.

On NSH 0.10.1, saved widths and column order apply at mount. Users can drag columns, but changing the order in application state does not reorder an already mounted table. The `controlled-column-order` feature requires an NSH build with [controlled column order](https://github.com/longbridge/nsh/pull/7140).

## Pagination and server windows

`filtered_rows` is the result size for the pager. `row_count` is the logical scroll extent. For a 21-row result with 10 rows per page:

- The last client page has `row_count = 1`. Position `0` refers to the last result.
- A server window starting at `20` has `row_count = 21` and `data_start = 20`. Position `20` refers to the first loaded row.

`TableSnapshot::row_id_at` handles both conventions. Native counts and offsets saturate at `u32::MAX`; the core uses `usize`. When loading a server window, update the rows and processing mode in one `batch` so the offset always matches the data. See the [interaction tests](../crates/nsh-table/tests/reactive.rs) for both modes.

## Roadmap

1. **v0.1 (Current)**: Pure-Rust headless engine (`nsh-table-core`) + `nsh-base::DataTable` adapter (`nsh-table`), compatible with published `nsh-base 0.10`.
2. **v0.2 (Controlled Column Order)**: Enable zero-remount controlled `columnOrder` by default once [longbridge/nsh#7140](https://github.com/longbridge/nsh/pull/7140) lands in a released `nsh-base`.
3. **v0.3 (TSX `nshm` Module)**: Add an optional `#[native_module("nsh-table")]` crate exporting the schema/filter/facet engine to TSX apps via `nsh add github:...` while reusing `nsh-table-core`.
4. **v0.4 (Query Serialization & Recipes)**: URL / query-string serialization for `TableState`, plus unstyled/token-driven reference recipes for Filter Bar, Column Chooser, Selection Bar, and Inspector Sheet.
