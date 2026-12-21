//! # `nsh-table`
//!
//! Native Shell (`nsh-base::DataTable`) adapter and full re-export of
//! [`nsh_table_core`].
//!
//! Rust NSH apps only need to depend on `nsh-table`:
//! - Define a [`TableSchema`] once with [`col`] factories.
//! - Use [`ReactiveTable`] to keep an existing table in sync with app signals.
//! - For one-time bindings, evaluate rows into a [`TableSnapshot`] via [`evaluate`].
//! - Produce `nsh-base::DataTable` inputs in one call via [`bind_data_table`].
//! - Feed `DataTable` callbacks back into [`TableState`] via [`apply_sort_change`],
//!   [`apply_column_resize`], [`apply_column_move`], and [`apply_row_press`].

pub mod bridge;
pub mod events;
pub mod reactive;

pub use bridge::{
    DataTableBinding, bind_data_table, from_data_table_sort, to_data_table_column,
    to_data_table_sort,
};
pub use events::{
    RowPressOutcome, apply_column_move, apply_column_resize, apply_row_press, apply_sort_change,
};
pub use nsh_table_core::*;
pub use reactive::{ReactiveTable, TableView};
