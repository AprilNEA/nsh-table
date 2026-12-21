//! # `nsh-table-core`
//!
//! A zero-dependency, pure-Rust headless table engine and single-source-of-truth
//! [`TableSchema`] designed to pair with `nsh-base::DataTable` (or any virtualized
//! table renderer).
//!
//! ## Core Concepts
//!
//! - [`TableSchema`] & [`col`]: declare each column once and derive layout specs,
//!   filter descriptors, cross-filtered facets, and detail-sheet projections.
//! - [`ColumnPreferences`]: schema-evolution-safe column order, visibility, and width
//!   persistence preserving pin zones and hidden-column anchors.
//! - [`SortingState`] & [`natural_cmp`]: single- and multi-column sorting with
//!   allocation-free natural string comparison.
//! - [`FilterState`] & [`FacetMap`]: global quick search plus per-column text, enum,
//!   tag, numeric-range, and timestamp-range filters with cross-filtered facets.
//! - [`RowSelectionState`]: stable domain-ID selection with Shift-range and tri-state
//!   header support.
//! - [`evaluate`] & [`ProcessingMode`]: cleanly separates state from optional
//!   in-memory processing (`Client` vs `Manual`).

pub mod cell;
pub mod col;
pub mod column;
pub mod filter;
pub mod model;
pub mod preferences;
pub mod schema;
pub mod selection;
pub mod sort;

pub use cell::{CellContent, DisplayPreset, StatusTone, flatten_single_line};
pub use column::{
    ColumnAlign, ColumnDef, ColumnDefaults, DetailField, DetailPlacement, ResolvedColumnSpec,
};
pub use filter::{
    ColumnFacet, FacetMap, FilterDatum, FilterField, FilterKind, FilterOption, FilterState,
    FilterValue,
};
pub use model::{EmptyKind, PaginationState, ProcessingMode, TableSnapshot, TableState, evaluate};
pub use preferences::{ColumnDescriptor, ColumnPin, ColumnPreferences};
pub use schema::{TableSchema, TableSchemaBuilder};
pub use selection::{CheckState, RowSelectionState};
pub use sort::{SortDirection, SortEntry, SortValue, SortingState, natural_cmp};
