//! Helpers that sync `nsh_base::DataTable` user events back into [`TableState`].

use nsh_base::{DataTableColumnMove, DataTablePress, DataTableSort};
use nsh_core::{Points, prelude::SharedString};
use nsh_table_core::{TableSchema, TableSnapshot, TableState};

use crate::bridge::from_data_table_sort;

/// Outcome of mapping a [`DataTablePress`] onto domain row identity.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RowPressOutcome {
    /// Stable domain ID of the pressed row.
    pub row_id: String,
    /// Whether `state.selection` was mutated (Shift-range or Cmd/Ctrl toggle).
    pub selection_changed: bool,
}

/// Applies a `DataTable` `on_sort_change` callback payload into `state.sorting`.
pub fn apply_sort_change(state: &mut TableState, sort: Option<&DataTableSort>) {
    state.sorting.set_single(sort.map(from_data_table_sort));
}

/// Applies a `DataTable` `on_column_resize` callback payload into `state.columns`.
pub fn apply_column_resize(state: &mut TableState, key: &SharedString, width: Points) {
    state.columns.set_width(key.as_str(), width.0);
}

/// Applies a `DataTable` `on_column_move` callback payload into `state.columns`,
/// honoring the full model order from NSH #7140, hidden columns included.
/// Older NSH versions report visible keys only; those keep hidden anchors.
pub fn apply_column_move<T: 'static>(
    state: &mut TableState,
    schema: &TableSchema<T>,
    event: &DataTableColumnMove,
) {
    let keys: Vec<String> = event.order.iter().map(|k| k.to_string()).collect();
    let descriptors = schema.descriptors();
    state.columns = state.columns.reconcile(&descriptors);
    let includes_hidden = keys.iter().any(|key| !state.columns.is_visible(key));
    if includes_hidden {
        // Do not merge a complete order as visible-only: that duplicates or
        // relocates hidden keys. Reconcile also sanitizes stale/duplicate keys.
        state.columns.order = keys;
        state.columns = state.columns.reconcile(&descriptors);
    } else {
        state.columns.apply_visible_order(&keys, &descriptors);
    }
}

/// Maps a `DataTable` `on_row_press` event onto stable domain row identity and
/// handles modifier-based multi-row selection (`Shift` for range, `Cmd`/`Ctrl`
/// for toggle).
///
/// Plain presses (no modifier keys) return the pressed `row_id` with
/// `selection_changed: false` so the application can open a detail sheet or
/// manage single-row focus without clobbering multi-row selection.
pub fn apply_row_press(
    state: &mut TableState,
    snapshot: &TableSnapshot,
    press: &DataTablePress,
) -> Option<RowPressOutcome> {
    let row_id = snapshot.row_id_at(press.row as usize)?;
    Some(RowPressOutcome {
        selection_changed: select_row(state, &snapshot.visible_ids, row_id, press),
        row_id: row_id.to_owned(),
    })
}

pub(crate) fn select_row(
    state: &mut TableState,
    ids: &[String],
    id: &str,
    press: &DataTablePress,
) -> bool {
    if press.shift {
        state.selection.select_range(ids, id);
        true
    } else if press.platform || press.control {
        state.selection.toggle(id);
        true
    } else {
        false
    }
}
