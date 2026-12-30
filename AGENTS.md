# `nsh-table` Agent & Contributor Guide

## Architecture & Dependency Rules

1. **Dependencies point one way**:
   - `crates/nsh-table-core` has **zero UI dependencies** (only optional `serde`). Never depend on `nsh-core`, `nsh-base`, or any rendering crate inside `nsh-table-core`.
   - `crates/nsh-table` adapts `nsh-table-core` onto `nsh-base::DataTable` and re-exports `nsh_table_core::*` as a single entry point for Rust NSH apps.
2. **Headless boundary**:
   - Keep visual styling (theme tokens, colors, icons, shadows, CSS classes) out of `nsh-table-core` and `nsh-table`. Communicate visual intent through semantic enums (`DisplayPreset`, `StatusTone`, `ColumnAlign`, `CheckState`, `EmptyKind`).
3. **One source of truth**:
   - Every column attribute (layout, sorting, filtering, detail projection, description) is declared once on `ColumnDef<T>` inside `TableSchema<T>`. Do not add parallel column registries.
4. **Module layout**:
   - Keep one focused concept per source file (`cell.rs`, `column.rs`, `col.rs`, `schema.rs`, `preferences.rs`, `sort.rs`, `filter.rs`, `selection.rs`, `model.rs`, `bridge.rs`, `events.rs`).
   - Keep tests in each crate's `tests/` directory rather than inline inside implementation files.
   - Keep source files concise (target under 400 lines; split before reaching 500).
5. **Upstream `nsh` compatibility**:
   - Default features of `nsh-table` must compile cleanly against the latest published `nsh-base` / `nsh-core` release on crates.io.
   - Keep unreleased NSH capabilities opt-in. In the 0.2 line, use NSH 0.11.1 or compatible: live order follows the `columns` key sequence, and per-column rendering uses `DataTableColumn::render_cell`. Both work without feature flags. The 0.1 line targets NSH 0.10.1. Never call the abandoned draft `column_order` API.

## Verification Before Finishing

Run all of the following before committing or opening a PR:

```sh
cargo test -p nsh-table-core
cargo test -p nsh-table-core --features serde
cargo test -p nsh-table
cargo clippy --workspace --all-targets -- -D warnings
cargo fmt --all -- --check
```
