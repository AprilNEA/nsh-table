# Architecture

Start with the [NSH guide](https://docs.rs/nsh-table/) or the [pure Rust guide](https://docs.rs/nsh-table-core/). This page explains where to keep state and how the two crates work together.

**Upgrading from 0.1.x:** `nsh-table` 0.2 targets NSH 0.11.1. Upgrade the app's NSH crates together, or stay on `nsh-table` 0.1.1 for NSH 0.10.1. `TableState`, `TableQuery` and `SavedView` keep their serialized formats. The two column features are now built in. The `controlled-column-order` and `column-render-cell` names are accepted for compatibility but no longer change the build.

## Two crates, one schema

`nsh-table-core` works on the application's own row type without UI dependencies. `TableSchema<T>` declares the stable row ID and a list of `ColumnDef<T>` values. A column supplies its value, sort and filter rules, detail field, and optional editor. The optional `serde` feature enables persistence without choosing a storage format.

`nsh-table` re-exports the core and connects it to the [native DataTable](https://nsh.dev/elements/data-table.md). Use `ReactiveTable` for a retained table or `bind_data_table` for a single snapshot. The NSH engine and test driver are dev-dependencies only. Applications supply controls, styling, requests, and persistence.

## Identity and loaded data

`evaluate` borrows a schema, a row slice, and `TableState`. Its `TableSnapshot` owns IDs and indices, not rows. IDs must be stable and unique. Use `source_index_at` to read the current input; keep `row_id_at` for delayed actions. Re-evaluate after modifying or replacing the slice: bounds checks cannot detect a different row at the same index.

`filtered_rows` is the result size for the pager. `row_count` is the logical scroll extent. For a 21-row result with 10 rows per page:

- `Client` filters, sorts, then paginates. On the last page, `row_count = 1` and position `0` refers to the last result.
- `Manual` respects server order. For a window with `row_count = 21` and `data_start = 20`, position `20` refers to the first loaded row. Earlier rows and any stale tail beyond the reported total are not actionable.

The core uses `usize`; native counts and offsets saturate at `u32::MAX`. Update the rows and the server offset in one NSH `batch`.

### Selection across pages

`toggle_all_visible` changes only the supplied IDs and leaves the Shift anchor alone. A row can still be the anchor after you uncheck it. For large pages, the header and bulk toggle can walk consecutive selected IDs in either direction. IDs need not be sorted or unique: a mismatch falls back to individual membership checks. When records are deleted, call `selection.retain_existing(&all_ids)` with the complete list of valid IDs. Passing only one page or the current server window drops off-page selections and any anchor outside that window.

### Client pages and facets

With no search, effective filters, sorting or faceted columns, `evaluate` builds only the requested page's indices and IDs. Unsorted searches and filters still scan the input for `filtered_rows` but retain at most one page of matching indices. If a saved page is past the end, the snapshot uses the last page without changing the caller's state. Sorted queries still retain all matching indices and primary keys while sorting.

Facets describe the full result **before** pagination, excluding only their own column's constraint. Global search always applies. A row failing one constraint can contribute only to that column's facet; a row failing two cannot contribute at all. Each tag counts once per row, even if the input repeats it. Declared enum options stay present at zero; number and time bounds are omitted when there is no qualifying value. Keep extractors pure: the evaluator shares each filter datum between matching and aggregation within one query.

### Search and text filters

Global search checks primary and secondary text separately. A match in either field of any searchable column is enough. If no columns opt in, search covers all columns, including hidden ones. `filter_text()` checks only that column's primary text. Every active column filter must pass, even if the global search already matched. The evaluator can share the cell read when both rules use the same column.

Queries ignore surrounding whitespace, not whitespace inside a field. Matching uses whole-string Unicode lowercase followed by substring search: `École` matches `ÉCOLE`, but `Straße` does not match `STRASSE`. There is no locale-specific case folding or accent removal. Enum and tag selections still match exact values, and facet labels keep their original spelling.

### Stable sorting

Every page has the same order as a slice of the full stable sort. Rows tied on all keys keep their input order, even in descending sorts. Use a unique final key if ties must remain in the same order across data refreshes that change the input sequence.

The client extracts the primary key once per matching row when sorting is needed. Later keys are needed only within ties that intersect the requested page. The evaluator reuses a key buffer across groups, comparing very large secondary strings on demand instead of keeping an unbounded copy. For small pages it can partition on an earlier key instead of sorting every match. A tie crossing either page boundary is resolved as a whole, including rows outside the page. This keeps later keys and input-order ties correct. Extractors must be deterministic; their call counts are not part of the API.

**Custom extractors since 0.2.2:** integers and floats compare numerically without rounding integers through `f64`. Negative zero sorts before integer zero, which ties with positive zero. Ascending order across variants is numbers, booleans, natural text, lexical text, NaNs, then missing values. Descending reverses that order. Previously, converting unlike values to text could make comparisons contradict each other. Use one text variant throughout a column if you want all values ordered as strings.

## Query, saved view, or full state?

| Value | Contains | Use |
| --- | --- | --- |
| `TableQuery` | Search, column filters, sorting, pagination | Request parameters or URL state |
| `SavedView` | Query and column preferences | Reopen a view without selecting old records |
| `TableState` | View, selected IDs, and range anchor | Live application state; existing serialization stays compatible |

`state.query()` takes a snapshot. `state.apply_query(&query)` trusts its input. For stored or external data, use `query.restore(&schema)` or `SavedView::restore_into(&schema, &mut state)`. Restoration reports dropped or repaired settings, reconciles column preferences, and preserves the target's selection. A removed filter can broaden a result: review `restore` before applying it if silent changes would be surprising. The application owns record names, versioning, storage and request cancellation.

Restoring a query checks each filter against the current schema before copying its value. For example, a large list of selected tags is not copied if its column has disappeared. For many settings on a wide table, restoration builds a temporary lookup from borrowed keys. It never reads business rows or retains a second schema. Repairs are reported in sort priority order, then filter key order, then pagination and layout order.

## What updates a mounted table?

Create the binding once. Share an `Rc<TableSchema<T>>` with other controls that need the same schema.

- **Requests:** read `table.view().query()` as an NSH memo. Sorting, filters and pagination change the query. Selection, layout and a newly received data batch do not. The local model also tracks the input rows and processing mode.
- **Selection:** a click or Enter activates a row by ID. Cmd/Ctrl and Shift change business selection, independently of keyboard focus. `toggle_all_visible` affects only the loaded batch. `with_row_at` borrows one row's identity; `map_loaded_rows` visits the full loaded page or window, not just the viewport. Only `RowInfo::is_selected()` reads selection.
- **Cells:** native text is the default. `render_cell` opts the entire table into NSH's custom path. It reads the column by key, not position, and supplies `CellInfo` with the original content and display preset. Return `None` for a single-line text fallback. Only visible custom cells need this extra accessor pass. Keep render callbacks pure; capture an owned ID for a later action.
- **Layout:** the grid owns an active drag. The adapter records widths without replacing column definitions on each resize step. Visibility updates refresh definitions. Reconciled order changes also refresh definitions, including drag writeback, without remounting the grid or re-evaluating rows. Width-only, selection, and query updates do not refresh definitions. The adapter compares order and visibility by value, reusing each unchanged field instead of copying all its keys on every state update.

In `Manual` mode, a query change requests new data; it does not filter or sort the batch on screen. The mounted table keeps IDs for just the prefix inside the server total. A new total or offset updates counts and row coordinates without rereading IDs if that prefix stays the same. Changing the prefix length, replacing the rows or changing a signal read by the ID extractor refreshes the IDs. An empty batch with a positive total still reports `NonEmpty`. Switching to `Client` applies the latest query immediately.

The native text binding tracks the ordered source indices, the rows signal and any signals read by cell accessors. A new server total, offset or facet count alone does not reformat the same batch. Clipping a window, reordering its rows or replacing the input still refreshes the text, even when IDs are unchanged. Consecutive indices use a range; a sparse or reordered batch keeps one extra index per loaded row for exact comparison.

### Column rendering

Bind only the columns that need custom elements:

```rust
let table = table.render_column("health", |cell| {
    Some(text(format!("{}: {}", cell.row().id(), cell.content().text)))
});
```

The adapter attaches the same renderer to the matching key after a move or visibility change. Chain calls for different keys; the last call for a key wins. A column renderer takes precedence over `render_cell`, regardless of call order. Without either, NSH draws native text. Returning `None` from either callback creates a single-line text element; it does not delegate to another renderer or opt back into native drawing. Native data still includes text for every column. Only custom cells need a second read for structured `CellInfo`.

Each custom renderer remembers one schema position. It checks the current key before using that position and searches the schema on a mismatch. It never saves a native display index, row or cell value. Changing row data or accessor signals still refreshes the content.

### Native column strings

The adapter copies dynamic column keys, titles and the primary sort key directly into NSH's shared string storage. The native values do not borrow a temporary resolved column or the table state. Column order uses the same native keys as the definitions, including hidden columns. No case folding or Unicode normalization is applied to keys.

### Single-line display and copy

`CellContent::full_single_line()` borrows a cell. `into_single_line()` consumes it and can reuse its existing string. Both trim each field, replace runs of Unicode whitespace with a single ASCII space, and join nonempty fields with ` · `. Starting with 0.2.4 this also handles line and paragraph separators, vertical tabs and non-breaking spaces consistently, even without a trailing newline. The native grid receives this flattened value for display, sizing and copy, including for hidden and custom columns. Search, sorting and `CellInfo::content()` still use the original fields.

### Column order compatibility

`toggle_visibility` and `set_visible` refuse to hide the last visible column. Repeated occurrences of one key in an unreconciled order share the same visibility flag. The check stops once it has enough evidence that another column will remain visible. Reconcile saved preferences against the current schema to remove stale keys first.

NSH follows the sequence of keys in `columns` within each fixed zone. The adapter writes the complete order back after a drag, including hidden columns. If the user then resets a saved layout, the input sequence changes and the mounted grid reorders. Resized widths follow their keys. Do not retain a definition index across a move.

`DataTableBinding::column_order` remains available for inspection; it is not a native prop. The public move helper also accepts visible-only payloads, preserving hidden anchors.

`ordered_columns` and `visible_columns` reconcile against borrowed definitions without creating an owned preferences snapshot or a persistent key index. New keys follow saved keys within each pin zone. Hidden keys still occupy slots for `move_by`, which stops at the zone boundary even for extreme signed offsets. `ordered_columns` drops invalid user widths before applying the schema defaults; `resolved_columns` uses the supplied preferences as-is in definition order.

Run the retained-grid regressions with the published dependencies:

```sh
cargo test --locked -p nsh-table --test column_order --test column_render
cargo test --locked -p nsh-table --test scroll_cost -- --nocapture
```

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

`GroupedSnapshot::new(&rows, &snapshot, |r| r.region.as_str())` groups by first appearance. Each visible entry is checked before the first key lookup. The accessor runs once per entry in snapshot order. Equal keys retain the first key instance, and `Group::rows` returns a contiguous slice even for a single member. `Group::fold` works on typed, borrowed rows, including collapsed members. Use a snapshot without client pagination for totals over all matches. A server window cannot supply global aggregates.

`TreeSnapshot::new(&rows, &snapshot, |r| r.parent.as_deref())` uses stable parent IDs. A missing parent makes a row a root. Roots and siblings stay in snapshot order. Duplicate IDs, bad indices and cycles are errors. Traversal is iterative even for a deep chain. The tree stores a first child and a next sibling per row. An iterator remembers only where to resume after descending into a branch. Calling `items(&expansion).take(25)` does not queue all remaining roots or siblings, even for a wide forest.

Both projections use caller-owned `Expansion` and emit local display items. They do not rewrite the query, insert synthetic IDs into selection, or turn group headers into server offsets. The application decides how to render those items.

## Validated writes

Columns are read-only unless declared with `editable_with`. The application passes a mutable slice and `CellEdit` values to `commit_edits`. The core resolves all addresses first, clones only targeted rows, then validates changes in order. Unknown or ambiguous addresses, read-only cells, invalid input or a changed row ID reject the entire batch. Errors identify the edit, row and column.

For a large paste into a wide table, the core scans the schema once for the requested keys. It does not maintain a second column registry. A single target needs no lookup map, but proving a row ID is unique still requires checking the other loaded rows. The batch keeps one resolved address per edit. Repeated edits to a cell are not coalesced: each editor sees prior staged changes, and its row ID must still match before the next edit runs.

Only the commit operation needs `T: Clone`. The guarantee covers independent row values, not writes through shared interior state, panics, or external effects. Keep editors pure and perform persistence separately. The library does not prescribe an editor widget or a network transaction.

## Verification toward 1.0

See [Benchmarks](benchmarks.md) for the 0.1.1 to 0.2.18 core comparison, the raw samples and how to repeat it. The local suites below measure one checkout at a time. Neither times a mounted grid update.

- Run `cargo run -p nsh-table --example fleet_workflow` for the [desktop workflow](../crates/nsh-table/examples/fleet_workflow.rs) under NSH Headless. The [interaction tests](../crates/nsh-table/tests/workflows.rs) exercise input and reactive updates, not visual appearance.
- Run `cargo bench --locked -p nsh-table-core --bench workflows` for 10k and 100k rows. Compare medians on the same machine. The [retained-grid tests](../crates/nsh-table/tests/reactive.rs) also count accessor calls so selection and resizing cannot silently reprocess the full dataset.
- Run `cargo bench --locked -p nsh-table --bench binding` to time one-shot native data projection for four columns, including a hidden column. It excludes query evaluation, layout and painting.
- Before a stable release, review the public API and saved-data compatibility, check the declared minimum toolchains, and verify keyboard, focus and visuals in a desktop application. Keep upstream-only features opt-in until a released NSH build passes the same interaction suite.
