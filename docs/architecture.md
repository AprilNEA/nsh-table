# Architecture

Start with the [NSH guide](https://docs.rs/nsh-table/) or the [pure Rust guide](https://docs.rs/nsh-table-core/). This page explains where to keep state and how the two crates work together.

**Upgrading from 0.1.0:** the existing `TableState` format is unchanged. Version 0.1.1 adds query and view snapshots, custom cells, grouping, trees, and validated edits. A manual window now excludes stale rows beyond the server's reported total.

## Two crates, one schema

`nsh-table-core` works on the application's own row type without UI dependencies. `TableSchema<T>` declares the stable row ID and a list of `ColumnDef<T>` values. A column supplies its value, sort and filter rules, detail field, and optional editor. The optional `serde` feature enables persistence without choosing a storage format.

`nsh-table` re-exports the core and connects it to the [native DataTable](https://nsh.dev/elements/data-table.md). Use `ReactiveTable` for a retained table or `bind_data_table` for a single snapshot. The NSH engine and test driver are dev-dependencies only. Applications supply controls, styling, requests, and persistence.

## Identity and loaded data

`evaluate` borrows a schema, a row slice, and `TableState`. Its `TableSnapshot` owns IDs and indices, not rows. IDs must be stable and unique. Use `source_index_at` to read the current input; keep `row_id_at` for delayed actions. Re-evaluate after modifying or replacing the slice: bounds checks cannot detect a different row at the same index.

`filtered_rows` is the result size for the pager. `row_count` is the logical scroll extent. For a 21-row result with 10 rows per page:

- `Client` filters, sorts, then paginates. On the last page, `row_count = 1` and position `0` refers to the last result.
- `Manual` respects server order. For a window with `row_count = 21` and `data_start = 20`, position `20` refers to the first loaded row. Earlier rows and any stale tail beyond the reported total are not actionable.

The core uses `usize`; native counts and offsets saturate at `u32::MAX`. Update the rows and the server offset in one NSH `batch`.

## Query, saved view, or full state?

| Value | Contains | Use |
| --- | --- | --- |
| `TableQuery` | Search, column filters, sorting, pagination | Request parameters or URL state |
| `SavedView` | Query and column preferences | Reopen a view without selecting old records |
| `TableState` | View, selected IDs, and range anchor | Live application state; existing serialization stays compatible |

`state.query()` takes a snapshot. `state.apply_query(&query)` trusts its input. For stored or external data, use `query.restore(&schema)` or `SavedView::restore_into(&schema, &mut state)`. Restoration reports dropped or repaired settings, reconciles column preferences, and preserves the target's selection. A removed filter can broaden a result: review `restore` before applying it if silent changes would be surprising. The application owns record names, versioning, storage and request cancellation.

## What updates a mounted table?

Create the binding once. Share an `Rc<TableSchema<T>>` with other controls that need the same schema.

- **Requests:** read `table.view().query()` as an NSH memo. Sorting, filters and pagination change the query. Selection, layout and a newly received data batch do not. The local model also tracks the input rows and processing mode.
- **Selection:** a click or Enter activates a row by ID. Cmd/Ctrl and Shift change business selection, independently of keyboard focus. `toggle_all_visible` affects only the loaded batch. `with_row_at` borrows one row's identity; `map_loaded_rows` visits the full loaded page or window, not just the viewport. Only `RowInfo::is_selected()` reads selection.
- **Cells:** native text is the default. `render_cell` opts the entire table into NSH's custom path. It reads the column by key, not position, and supplies `CellInfo` with the original content and display preset. Return `None` for a single-line text fallback. Only visible custom cells need this extra accessor pass. Keep render callbacks pure; capture an owned ID for a later action.
- **Layout:** the grid owns an active drag. The adapter records widths without replacing column definitions on each resize step. Visibility updates refresh definitions. With `controlled-column-order`, reconciled order changes also refresh definitions, including drag writeback, without remounting the grid or re-evaluating rows. Width-only, selection, and query updates do not refresh definitions.

### Column order compatibility

Both feature modes compile with published NSH 0.10.1 and emit column definitions in reconciled preference order, including hidden columns. `DataTableBinding::column_order` remains public metadata for compatibility; it is not a native prop. The `controlled-column-order` feature name is retained, but the adapter never calls the draft `.column_order()` API.

The merged [longbridge/nsh#7140](https://github.com/longbridge/nsh/pull/7140) uses the key sequence in `columns` as its order input. A changed sequence reorders within fixed zones, and widths follow keys. The same sequence preserves the user's drag order during other definition edits. Keeping definitions synchronized with drag writeback is essential: a later reset must change that sequence, even when resetting to the original schema order. Native definition indices can change after a reorder; resolve columns by key rather than retaining their old indices.

On NSH 0.10.1, saved order seeds mount but does not live-reorder a mounted grid, even with the feature enabled. Leave the feature off on that release unless you specifically need order tracking; enabling it cannot backport native behavior. `on_column_move` accepts both 0.10.1's visible-only order (preserving hidden anchors) and #7140's full order (preserving the native hidden positions).

The ordinary interaction suite runs on 0.10.1 in both feature modes. The two live-order tests in `tests/column_order.rs` are explicitly ignored because they require both #7140 and the header refresh fix in [longbridge/nsh#7217](https://github.com/longbridge/nsh/pull/7217). With #7140 alone, the model can be correct while a retained header still shows the old title or resize handle. After resolving all NSH dependencies to a compatible build, run them with:

```sh
cargo test -p nsh-table --features controlled-column-order --test column_order -- --ignored
```

They exercise native drag writeback, repeated reset, external order restoration, hide/show, widths by key, and retained grid identity. Do not run them against 0.10.1 as evidence of live-order support.

## Fleet column policies

Keep keys independent of labels. When splitting an Agent column, keep `agent` for status, add `agent_version` with `.hidden()`, and restore the view against the new schema. Reset with `state.columns.reset(&schema.descriptors())`, not the saved layout. The [migration tests](../crates/nsh-table-core/tests/fleet_layout.rs) cover both languages and current defaults.

Hiding a column need not remove its sort. If the application wants both, change them in one signal update. Preserve the remaining keys and their directions; never infer a new key from a display index.

```rust
state.update(|s| {
    if s.columns.set_visible("agent_version", false) {
        s.sorting.entries.retain(|e| e.key != "agent_version");
    }
});
```

For a compact list, resolve `schema.visible_columns(&state.columns)` once per layout. Each borrowed definition supplies its title and `cell_of(row)` with the full value. Use `view.with_row_at` or `view.map_loaded_rows` to resolve native positions against the current row signal. Ellipses, tooltips, and status indicators belong in rendering, not in sort keys. See the [keyboard and long-value tests](../crates/nsh-table/tests/fleet_columns.rs).

## Grouping and hierarchy

`GroupedSnapshot::new(&rows, &snapshot, |r| r.region.as_str())` groups by first appearance. `Group::fold` works on typed, borrowed rows, including collapsed members. Use a snapshot without client pagination for totals over all matches. A server window cannot supply global aggregates.

`TreeSnapshot::new(&rows, &snapshot, |r| r.parent.as_deref())` uses stable parent IDs. A missing parent makes a row a root. Roots and siblings stay in snapshot order. Duplicate IDs, bad indices and cycles are errors. Traversal is iterative even for a deep chain.

Both projections use caller-owned `Expansion` and emit local display items. They do not rewrite the query, insert synthetic IDs into selection, or turn group headers into server offsets. The application decides how to render those items.

## Validated writes

Columns are read-only unless declared with `editable_with`. The application passes a mutable slice and `CellEdit` values to `commit_edits`. The core resolves all addresses first, clones only targeted rows, then validates changes in order. Unknown or ambiguous addresses, read-only cells, invalid input or a changed row ID reject the entire batch. Errors identify the edit, row and column.

Only the commit operation needs `T: Clone`. The guarantee covers independent row values, not writes through shared interior state, panics, or external effects. Keep editors pure and perform persistence separately. The library does not prescribe an editor widget or a network transaction.

## Verification toward 1.0

- Run `cargo run -p nsh-table --example fleet_workflow` for the [desktop workflow](../crates/nsh-table/examples/fleet_workflow.rs) under NSH Headless. The [interaction tests](../crates/nsh-table/tests/workflows.rs) exercise input and reactive updates, not visual appearance.
- Run `cargo bench -p nsh-table-core --bench workflows` for 10k and 100k rows. Compare medians on the same machine. The [retained-grid tests](../crates/nsh-table/tests/reactive.rs) also count accessor calls so selection and resizing cannot silently reprocess the full dataset.
- Before a stable release, review the public API and saved-data compatibility, check the declared minimum toolchains, and verify keyboard, focus and visuals in a desktop application. Keep upstream-only features opt-in until a released NSH build passes the same interaction suite.
