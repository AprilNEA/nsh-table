//! Ergonomic column factories (`col::text`, `col::mono`, `col::number`, etc.).

use std::sync::Arc;

use crate::{
    cell::{CellContent, DisplayPreset, StatusTone},
    column::{ColumnAlign, ColumnDef},
    filter::FilterOption,
    sort::SortValue,
};

/// Plain text column (default natural-sortable and searchable).
pub fn text<T: 'static>(
    key: impl Into<String>,
    title: impl Into<String>,
    accessor: impl Fn(&T) -> String + Send + Sync + 'static,
) -> ColumnDef<T> {
    let accessor = Arc::new(accessor);
    let a = accessor.clone();
    ColumnDef::new(key, title, DisplayPreset::Text, move |row| {
        CellContent::text(a(row))
    })
    .searchable()
    .sortable_natural()
}

/// Monospace identifier, code, or IP column (default natural-sortable and searchable).
pub fn mono<T: 'static>(
    key: impl Into<String>,
    title: impl Into<String>,
    accessor: impl Fn(&T) -> String + Send + Sync + 'static,
) -> ColumnDef<T> {
    let accessor = Arc::new(accessor);
    let a = accessor.clone();
    ColumnDef::new(key, title, DisplayPreset::Mono, move |row| {
        CellContent::text(a(row))
    })
    .searchable()
    .sortable_natural()
}

/// Right-aligned numeric column with exact numeric sorting.
pub fn number<T: 'static>(
    key: impl Into<String>,
    title: impl Into<String>,
    value: impl Fn(&T) -> Option<f64> + Send + Sync + 'static,
    format: impl Fn(f64) -> String + Send + Sync + 'static,
) -> ColumnDef<T> {
    let value = Arc::new(value);
    let format = Arc::new(format);
    let v_cell = value.clone();
    let f_cell = format.clone();
    let v_sort = value.clone();
    ColumnDef::new(
        key,
        title,
        DisplayPreset::Number { unit: None },
        move |row| match v_cell(row) {
            Some(n) => CellContent::number(n, f_cell(n)),
            None => CellContent::text("—"),
        },
    )
    .align(ColumnAlign::End)
    .sortable_by(move |row| match v_sort(row) {
        Some(n) => SortValue::Float(n),
        None => SortValue::None,
    })
}

/// Status badge column with optional secondary text and reserved lamp `fit_padding`.
pub fn status<T: 'static>(
    key: impl Into<String>,
    title: impl Into<String>,
    accessor: impl Fn(&T) -> CellContent + Send + Sync + 'static,
) -> ColumnDef<T> {
    ColumnDef::new(key, title, DisplayPreset::StatusWithSecondary, accessor)
        .fit_padding(32.0)
        .sortable_natural()
}

/// Enum badge column with automatic faceted checkbox filter and natural sort.
pub fn enum_badge<T: 'static>(
    key: impl Into<String>,
    title: impl Into<String>,
    options: Vec<FilterOption>,
    value: impl Fn(&T) -> String + Send + Sync + 'static,
    tone: impl Fn(&str) -> StatusTone + Send + Sync + 'static,
) -> ColumnDef<T> {
    let value = Arc::new(value);
    let v_cell = value.clone();
    let v_filter = value.clone();
    ColumnDef::new(key, title, DisplayPreset::Badge, move |row| {
        let v = v_cell(row);
        let t = tone(&v);
        CellContent::badge(v, t)
    })
    .fit_padding(32.0)
    .sortable_natural()
    .filter_enum(options, move |row| v_filter(row))
}

/// Timestamp column (Unix seconds) with chronological sorting and time-range filter.
pub fn timestamp<T: 'static>(
    key: impl Into<String>,
    title: impl Into<String>,
    epoch_secs: impl Fn(&T) -> Option<i64> + Send + Sync + 'static,
    format: impl Fn(i64) -> String + Send + Sync + 'static,
) -> ColumnDef<T> {
    let epoch_secs = Arc::new(epoch_secs);
    let format = Arc::new(format);
    let t_cell = epoch_secs.clone();
    let f_cell = format.clone();
    let t_sort = epoch_secs.clone();
    let t_filter = epoch_secs.clone();
    ColumnDef::new(
        key,
        title,
        DisplayPreset::Timestamp,
        move |row| match t_cell(row) {
            Some(ts) => CellContent::text(f_cell(ts)),
            None => CellContent::text("—"),
        },
    )
    .sortable_by(move |row| match t_sort(row) {
        Some(ts) => SortValue::Int(ts),
        None => SortValue::None,
    })
    .filter_time_range(move |row| t_filter(row))
}

/// Custom column rendered by the application.
pub fn custom<T: 'static>(
    key: impl Into<String>,
    title: impl Into<String>,
    kind: impl Into<String>,
    accessor: impl Fn(&T) -> CellContent + Send + Sync + 'static,
) -> ColumnDef<T> {
    ColumnDef::new(key, title, DisplayPreset::Custom(kind.into()), accessor)
}
