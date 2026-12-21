//! Reactive tables for Rust [Native Shell](https://nsh.dev/elements/data-table.md) apps.
//!
//! Run `cargo add nsh-table` in an NSH app. This crate re-exports
//! [`nsh_table_core`]; use the core alone if you do not need the native grid.
//!
//! # Mount a table
//!
//! Build the schema once inside an NSH component. Your app owns the rows and
//! [`TableState`]. Updating either signal keeps the same native grid mounted.
//!
//! ```no_run
//! use nsh_core::prelude::*;
//! use nsh_table::{col, ProcessingMode, ReactiveTable, TableSchema, TableState};
//!
//! #[derive(PartialEq)]
//! struct Host { id: u64, name: String }
//!
//! fn hosts(rows: ReadSignal<Vec<Host>>) -> impl IntoElement {
//!     let schema = TableSchema::builder(|h: &Host| h.id.to_string())
//!         .column(col::text("name", "Host", |h: &Host| h.name.clone()))
//!         .build();
//!     let state = signal(TableState {
//!         columns: schema.default_preferences(),
//!         ..TableState::default()
//!     });
//!     let table = ReactiveTable::new(schema, rows, state, ProcessingMode::Client)
//!         .on_activate(|id| println!("Open host {id}"));
//!     let result = table.view();
//!     view().flex_1()
//!         .child(text(move || format!("{} matches", result.filtered_rows())))
//!         .child(table.into_element().flex_1())
//! }
//! ```
//!
//! # Common tasks
//!
//! - **Read or select rows.** Use [`TableView::with_row_at`] for one native
//!   position or [`TableView::map_loaded_rows`] for the current batch. Keep
//!   [`RowInfo::id`] for later actions, never an index across a refresh.
//! - **Render a status or action.** [`ReactiveTable::render_cell`] receives
//!   [`CellInfo`]. Return `None` for a plain text cell. Omit the renderer to
//!   use the native text path throughout.
//! - **Fetch server data.** Subscribe to [`TableView::query`] instead of all
//!   state. In [`ProcessingMode::Manual`], update the rows and window offset
//!   in a single NSH `batch`. The application owns requests and cancellation.
//! - **Reopen a layout.** [`SavedView`] stores a query and column preferences,
//!   not selected records. [`SavedView::restore_into`] reports stale settings.
//! - **Organize or edit data.** Use [`GroupedSnapshot`] and [`TreeSnapshot`]
//!   for loaded rows. [`commit_edits`] validates a batch by stable ID and key.
//! - **Bind once.** Use [`evaluate`] and [`bind_data_table`] when your app
//!   manages refreshes and events itself.
//!
//! # Features
//!
//! `serde` enables serialization of state, queries, and saved views. The
//! `controlled-column-order` feature tracks preference order in the native
//! `columns` key sequence. It compiles with `nsh-base` 0.10.1, but live reorder
//! and reset require an NSH build containing [#7140](https://github.com/longbridge/nsh/pull/7140).
//! That change is merged; it does not add a `column_order` prop. On 0.10.1,
//! saved order seeds mount only. Both features are off by default.
//!
//! See the [runnable NSH workflow](https://github.com/AprilNEA/nsh-table/blob/master/crates/nsh-table/examples/fleet_workflow.rs)
//! for selection, view restoration, edits, and server windows on one grid.

pub mod bridge;
pub mod events;
pub mod reactive;
mod render;

pub use bridge::{
    DataTableBinding, bind_data_table, from_data_table_sort, to_data_table_column,
    to_data_table_sort,
};
pub use events::{
    RowPressOutcome, apply_column_move, apply_column_resize, apply_row_press, apply_sort_change,
};
pub use nsh_table_core::*;
pub use reactive::{ReactiveTable, TableView};
pub use render::{CellInfo, RowInfo};
