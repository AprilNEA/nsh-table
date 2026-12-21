//! Bridge from [`TableSchema`], [`TableState`], and [`TableSnapshot`] to
//! [`nsh_base::DataTable`].

use nsh_base::{
    DataTableAlign, DataTableColumn, DataTableRows, DataTableSort, DataTableSortDirection,
    data_table::ColumnFixed,
};
use nsh_core::{Points, prelude::SharedString};
use nsh_table_core::{
    ColumnAlign, ColumnPin, ResolvedColumnSpec, SortDirection, SortEntry, TableSchema,
    TableSnapshot, TableState,
};

/// Bundle of `nsh_base::DataTable` inputs derived from one schema, state, and snapshot.
pub struct DataTableBinding {
    /// Column definitions ready for `DataTable::columns`.
    ///
    /// When `controlled-column-order` is enabled, columns remain in schema definition
    /// order so column indices stay stable while [`Self::column_order`] drives display
    /// order. Otherwise columns are emitted in user preference order so column reordering
    /// works on published `nsh-base 0.10`.
    pub columns: Vec<DataTableColumn>,
    /// Complete model column order (including hidden columns).
    pub column_order: Vec<SharedString>,
    /// Column-major row data ready for `DataTable::data`.
    pub data: DataTableRows,
    /// Primary sort indicator ready for `DataTable::sort`.
    pub sort: Option<DataTableSort>,
    /// Total matched row count ready for `DataTable::row_count`.
    pub row_count: u32,
    /// Starting data row offset ready for `DataTable::data_start`.
    pub data_start: u32,
}

impl DataTableBinding {
    /// Creates a configured [`nsh_base::DataTableElement`] inside a live NSH
    /// reactive runtime.
    pub fn into_element(self) -> nsh_base::DataTableElement {
        let el = nsh_base::data_table()
            .columns(self.columns)
            .data(self.data)
            .sort(self.sort)
            .row_count(Some(self.row_count))
            .data_start(self.data_start);

        #[cfg(feature = "controlled-column-order")]
        let el = el.column_order(Some(self.column_order));

        el
    }
}

/// Converts a single [`ResolvedColumnSpec`] into a [`DataTableColumn`].
pub fn to_data_table_column(spec: &ResolvedColumnSpec) -> DataTableColumn {
    let mut col = DataTableColumn::default();
    col.key = SharedString::from(spec.key.clone());
    col.title = Some(SharedString::from(spec.title.clone()));
    col.width = spec.width.map(Points);
    col.min_width = spec.min_width.map(Points);
    col.max_width = spec.max_width.map(Points);
    col.fit_padding = spec.fit_padding.map(Points);
    col.grow = spec.grow;
    col.auto_fit = spec.auto_fit;
    col.align = match spec.align {
        ColumnAlign::Start => DataTableAlign::Start,
        ColumnAlign::Center => DataTableAlign::Center,
        ColumnAlign::End => DataTableAlign::End,
    };
    col.fixed = match spec.fixed {
        ColumnPin::None => ColumnFixed::None,
        ColumnPin::Left => ColumnFixed::Left,
        ColumnPin::Right => ColumnFixed::Right,
    };
    col.hidden = spec.hidden;
    col.sortable = spec.sortable;
    col.resizable = spec.resizable;
    col.movable = spec.movable;
    col.selectable = spec.selectable;
    col
}

/// Converts `SortingState::primary()` into an [`nsh_base::DataTableSort`].
pub fn to_data_table_sort(state: &TableState) -> Option<DataTableSort> {
    let primary = state.sorting.primary()?;
    let mut sort = DataTableSort::default();
    sort.key = SharedString::from(primary.key.clone());
    sort.direction = match primary.direction {
        SortDirection::Asc => DataTableSortDirection::Ascending,
        SortDirection::Desc => DataTableSortDirection::Descending,
    };
    Some(sort)
}

/// Converts an [`nsh_base::DataTableSort`] back into a [`SortEntry`].
pub fn from_data_table_sort(sort: &DataTableSort) -> SortEntry {
    SortEntry {
        key: sort.key.to_string(),
        direction: match sort.direction {
            DataTableSortDirection::Ascending => SortDirection::Asc,
            DataTableSortDirection::Descending => SortDirection::Desc,
        },
    }
}

/// Builds a complete [`DataTableBinding`] ready to pass into `nsh_base::data_table()`.
///
/// Populates [`DataTableRows`] in column-major order for fast native rendering.
pub fn bind_data_table<T: 'static>(
    schema: &TableSchema<T>,
    rows: &[T],
    state: &TableState,
    snapshot: &TableSnapshot,
) -> DataTableBinding {
    let reconciled = schema.reconcile_preferences(&state.columns);

    #[cfg(feature = "controlled-column-order")]
    let resolved = schema.resolved_columns(&reconciled);
    #[cfg(not(feature = "controlled-column-order"))]
    let resolved = schema.ordered_columns(&reconciled);

    let columns: Vec<DataTableColumn> = resolved.iter().map(to_data_table_column).collect();
    let column_order: Vec<SharedString> = reconciled
        .order
        .iter()
        .map(|k| SharedString::from(k.clone()))
        .collect();

    let mut data = DataTableRows::new(snapshot.visible_indices.len());
    for col in schema.columns() {
        let texts: Vec<String> = snapshot
            .visible_indices
            .iter()
            .map(|&idx| col.cell_of(&rows[idx]).full_single_line())
            .collect();
        data = data.texts(col.key.as_str(), texts);
    }

    DataTableBinding {
        columns,
        column_order,
        data,
        sort: to_data_table_sort(state),
        row_count: snapshot.filtered_rows as u32,
        data_start: snapshot.data_start as u32,
    }
}
