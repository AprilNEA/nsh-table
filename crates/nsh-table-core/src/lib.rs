//! # `nsh-table-core`
//!
//! A pure-Rust, headless table engine with no required dependencies or UI runtime.
//! Define columns once in a [`TableSchema`], keep user choices in [`TableState`],
//! and call [`evaluate`] to derive a snapshot for your renderer or application.
//!
//! ## Quick start
//!
//! Use stable domain IDs, not display positions, to identify rows. This example
//! searches in memory and resolves the first result back to the original slice.
//!
//! ```
//! use nsh_table_core::{col, evaluate, ProcessingMode, TableSchema, TableState};
//!
//! struct Host { id: u64, name: String }
//! let schema = TableSchema::builder(|host: &Host| host.id.to_string())
//!     .column(col::text("name", "Host", |host: &Host| host.name.clone()))
//!     .build();
//! let rows = vec![
//!     Host { id: 1, name: "worker-1".into() },
//!     Host { id: 2, name: "gateway".into() },
//! ];
//! let mut state = TableState::default();
//! state.filters.search = "worker".into();
//! let snapshot = evaluate(&schema, &rows, &state, ProcessingMode::Client);
//!
//! assert_eq!(snapshot.filtered_rows, 1);
//! assert_eq!(snapshot.row_id_at(0), Some("1"));
//! let index = snapshot.source_index_at(0).unwrap();
//! assert_eq!(rows[index].name, "worker-1");
//! ```
//!
//! ## Choose an API by task
//!
//! - **Find and select rows:** [`FilterState`], [`SortingState`], and
//!   [`PaginationState`] drive [`evaluate`]; [`TableSnapshot::source_index_at`]
//!   and [`TableSnapshot::row_id_at`] resolve display positions. Keep IDs across
//!   updates, not indices. [`RowSelectionState`] tracks selection by ID.
//! - **Save a view:** [`TableState::query`] captures query intent;
//!   [`SavedView::from_state`] also captures column preferences, never selection.
//!   Use [`SavedView::restore_into`] to reconcile a stored view with the current
//!   schema and inspect reported repairs. The application owns names and storage.
//! - **Group or build a tree:** [`GroupedSnapshot::new`] groups snapshot rows;
//!   [`Group::fold`] aggregates typed values. [`TreeSnapshot::new`] projects
//!   parent/child relationships. Both borrow rows and use caller-owned [`Expansion`].
//! - **Edit cells:** declare a validator and writer with
//!   [`ColumnDef::editable_with`], then pass [`CellEdit`] values to [`commit_edits`]
//!   by row ID and column key. Edits are staged on cloned rows; see its atomicity
//!   limits before using shared mutable data or external side effects.
//!
//! ## Processing and persistence boundaries
//!
//! [`ProcessingMode::Client`] filters, facets, sorts, and paginates the supplied
//! slice. In [`ProcessingMode::Manual`], your server or query layer does that work;
//! supply its total count, window offset, and loaded rows. Unloaded positions
//! cannot be resolved to rows or IDs. Grouping, tree relationships, and edits are
//! limited to the current snapshot or loaded rows: group counts and folds are not
//! server-global aggregates, and missing tree parents leave children at the root.
//!
//! Enable the optional `serde` Cargo feature to serialize supported state types,
//! including [`TableState`], [`TableQuery`], and [`SavedView`]. Deserialization does
//! not validate a query or view against a schema; use their restore methods.

pub mod cell;
pub mod col;
pub mod column;
pub mod edit;
pub mod filter;
pub mod group;
pub mod model;
pub mod preferences;
pub mod query;
pub mod schema;
pub mod selection;
pub mod sort;
pub mod tree;

pub use cell::{CellContent, DisplayPreset, StatusTone, flatten_single_line};
pub use column::{
    ColumnAlign, ColumnDef, ColumnDefaults, DetailField, DetailPlacement, ResolvedColumnSpec,
};
pub use edit::{CellEdit, EditError, EditErrorKind, commit_edits};
pub use filter::{
    ColumnFacet, FacetMap, FilterDatum, FilterField, FilterKind, FilterOption, FilterState,
    FilterValue,
};
pub use group::{Expansion, Group, GroupError, GroupItem, GroupRow, GroupedSnapshot};
pub use model::{EmptyKind, PaginationState, ProcessingMode, TableSnapshot, TableState, evaluate};
pub use preferences::{ColumnDescriptor, ColumnPin, ColumnPreferences};
pub use query::{QueryRestore, RestoreIssue, SavedView, TableQuery, ViewRestore};
pub use schema::{TableSchema, TableSchemaBuilder};
pub use selection::{CheckState, RowSelectionState};
pub use sort::{SortDirection, SortEntry, SortValue, SortingState, natural_cmp};
pub use tree::{TreeError, TreeRow, TreeSnapshot};
