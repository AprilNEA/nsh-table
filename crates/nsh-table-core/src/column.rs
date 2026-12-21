//! Strongly-typed column definitions, defaults, and resolved layout specs.

use std::sync::Arc;

use crate::{
    cell::{CellContent, DisplayPreset},
    filter::{FilterDatum, FilterKind, FilterOption},
    preferences::ColumnPin,
    sort::SortValue,
};

/// Horizontal alignment of a column.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub enum ColumnAlign {
    /// Leading edge (left in LTR layouts).
    #[default]
    Start,
    /// Centered.
    Center,
    /// Trailing edge (right in LTR layouts, typical for numeric columns).
    End,
}

/// How a column appears in a row's Detail Sheet / Inspector drawer.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum DetailPlacement {
    /// Excluded from the detail sheet.
    Hidden,
    /// Included using the column's `title`.
    Auto,
    /// Included with a custom label in the detail sheet.
    Labeled(String),
}

/// One projected field for a row's Detail Sheet.
#[derive(Debug, Clone, PartialEq)]
pub struct DetailField {
    /// Column key.
    pub key: String,
    /// Label to display in the detail sheet.
    pub label: String,
    /// Structured cell value for the row.
    pub value: CellContent,
    /// Semantic display preset.
    pub display: DisplayPreset,
}

/// Shared defaults applied to columns that omit optional layout flags.
#[derive(Debug, Clone, PartialEq)]
pub struct ColumnDefaults {
    /// Default column width in points.
    pub width: Option<f32>,
    /// Default minimum column width in points.
    pub min_width: Option<f32>,
    /// Default maximum column width in points.
    pub max_width: Option<f32>,
    /// Default extra horizontal padding used when fitting a column to its text.
    pub fit_padding: Option<f32>,
    /// Default resizable override.
    pub resizable: Option<bool>,
    /// Default movable override.
    pub movable: Option<bool>,
    /// Default single-line ellipsis hint.
    pub ellipsis: bool,
}

impl Default for ColumnDefaults {
    fn default() -> Self {
        Self {
            width: None,
            min_width: Some(64.0),
            max_width: None,
            fit_padding: Some(16.0),
            resizable: None,
            movable: None,
            ellipsis: true,
        }
    }
}

/// Materialized layout spec for one column, ready for a renderer or NSH adapter.
#[derive(Debug, Clone, PartialEq)]
pub struct ResolvedColumnSpec {
    /// Stable column identifier.
    pub key: String,
    /// Column header title.
    pub title: String,
    /// Optional semantic description (useful for tooltips, docs, or command bars).
    pub description: Option<String>,
    /// Resolved width in points (user width > column width > default width).
    pub width: Option<f32>,
    /// Resolved minimum width in points.
    pub min_width: Option<f32>,
    /// Resolved maximum width in points.
    pub max_width: Option<f32>,
    /// Resolved extra fit padding in points.
    pub fit_padding: Option<f32>,
    /// Optional flex-grow share of free horizontal width.
    pub grow: Option<f32>,
    /// Whether the renderer should auto-fit this column on first populated rows.
    pub auto_fit: bool,
    /// Horizontal alignment.
    pub align: ColumnAlign,
    /// Pinning zone.
    pub fixed: ColumnPin,
    /// Whether the column is hidden under current user preferences.
    pub hidden: bool,
    /// Whether the column can be sorted.
    pub sortable: bool,
    /// Per-column resize override.
    pub resizable: Option<bool>,
    /// Per-column drag-move override.
    pub movable: Option<bool>,
    /// Per-column cell-selection override.
    pub selectable: Option<bool>,
    /// Whether single-line ellipsis truncation is expected.
    pub ellipsis: bool,
    /// Semantic display preset.
    pub display: DisplayPreset,
    /// Whether this column requires a custom cell renderer rather than native text.
    pub needs_custom_cell: bool,
}

pub(crate) type CellExtractor<T> = Arc<dyn Fn(&T) -> CellContent + Send + Sync>;
pub(crate) type SortExtractor<T> = Arc<dyn Fn(&T) -> SortValue + Send + Sync>;
pub(crate) type FilterExtractor<T> = Arc<dyn Fn(&T) -> FilterDatum + Send + Sync>;
type CellEditor<T> = Arc<dyn Fn(&mut T, &str) -> Result<(), String> + Send + Sync>;

/// Strongly-typed definition of a single table column.
pub struct ColumnDef<T> {
    /// Stable column identifier.
    pub key: String,
    /// Column header title.
    pub title: String,
    /// Optional semantic description.
    pub description: Option<String>,
    /// Preferred initial width in points.
    pub width: Option<f32>,
    /// Minimum width in points.
    pub min_width: Option<f32>,
    /// Maximum width in points.
    pub max_width: Option<f32>,
    /// Extra room reserved for badges, icons, or padding when auto-fitting.
    pub fit_padding: Option<f32>,
    /// Optional flex-grow weight.
    pub grow: Option<f32>,
    /// Auto-fit to widest visible content on first populated rows.
    pub auto_fit: bool,
    /// Horizontal alignment.
    pub align: ColumnAlign,
    /// Pinning zone.
    pub fixed: ColumnPin,
    /// Hidden by default until the user enables it.
    pub default_hidden: bool,
    /// Per-column resize override.
    pub resizable: Option<bool>,
    /// Per-column drag-move override.
    pub movable: Option<bool>,
    /// Per-column cell-selection override.
    pub selectable: Option<bool>,
    /// Per-column ellipsis override.
    pub ellipsis: Option<bool>,
    /// Whether this column participates in global quick search.
    pub searchable: bool,
    /// Semantic display preset.
    pub display: DisplayPreset,
    /// Detail-sheet projection behavior.
    pub detail: DetailPlacement,
    cell: CellExtractor<T>,
    sort: Option<SortExtractor<T>>,
    filter: Option<(FilterKind, FilterExtractor<T>)>,
    editor: Option<CellEditor<T>>,
}

impl<T: 'static> ColumnDef<T> {
    pub(crate) fn new(
        key: impl Into<String>,
        title: impl Into<String>,
        display: DisplayPreset,
        cell: impl Fn(&T) -> CellContent + Send + Sync + 'static,
    ) -> Self {
        Self {
            key: key.into(),
            title: title.into(),
            description: None,
            width: None,
            min_width: None,
            max_width: None,
            fit_padding: None,
            grow: None,
            auto_fit: false,
            align: ColumnAlign::Start,
            fixed: ColumnPin::None,
            default_hidden: false,
            resizable: None,
            movable: None,
            selectable: None,
            ellipsis: None,
            searchable: false,
            display,
            detail: DetailPlacement::Auto,
            cell: Arc::new(cell),
            sort: None,
            filter: None,
            editor: None,
        }
    }

    /// Sets a human- or agent-readable description of this column.
    pub fn description(mut self, text: impl Into<String>) -> Self {
        self.description = Some(text.into());
        self
    }

    /// Enables editing with a parser and validator that mutates a staged row.
    ///
    /// Return `Err(message)` to reject the input. Columns are read-only by default.
    /// The callback must preserve the row ID and avoid external side effects or
    /// mutations through shared pointers; see [`crate::edit::commit_edits`].
    pub fn editable_with(
        mut self,
        editor: impl Fn(&mut T, &str) -> Result<(), String> + Send + Sync + 'static,
    ) -> Self {
        self.editor = Some(Arc::new(editor));
        self
    }

    /// Whether this column accepts cell edits. Does not require `T: Clone`.
    pub fn is_editable(&self) -> bool {
        self.editor.is_some()
    }

    pub(crate) fn edit_cell(&self, row: &mut T, value: &str) -> Result<(), String> {
        self.editor.as_ref().expect("editor checked before staging")(row, value)
    }

    /// Sets preferred column width in points.
    pub fn width(mut self, width: f32) -> Self {
        self.width = Some(width);
        self
    }

    /// Sets minimum column width in points.
    pub fn min_width(mut self, width: f32) -> Self {
        self.min_width = Some(width);
        self
    }

    /// Sets maximum column width in points.
    pub fn max_width(mut self, width: f32) -> Self {
        self.max_width = Some(width);
        self
    }

    /// Sets extra padding reserved when fitting this column to its text.
    pub fn fit_padding(mut self, padding: f32) -> Self {
        self.fit_padding = Some(padding);
        self
    }

    /// Sets the flex-grow weight used to absorb free horizontal table width.
    pub fn grow(mut self, weight: f32) -> Self {
        self.grow = Some(weight);
        self
    }

    /// Enables automatic width fitting once data first populates this column.
    pub fn auto_fit(mut self) -> Self {
        self.auto_fit = true;
        self
    }

    /// Sets horizontal cell and header alignment.
    pub fn align(mut self, align: ColumnAlign) -> Self {
        self.align = align;
        self
    }

    /// Pins this column to the leading (left) zone.
    pub fn pin_left(mut self) -> Self {
        self.fixed = ColumnPin::Left;
        self
    }

    /// Pins this column to the trailing (right) zone.
    pub fn pin_right(mut self) -> Self {
        self.fixed = ColumnPin::Right;
        self
    }

    /// Marks this column hidden by default.
    pub fn hidden(mut self) -> Self {
        self.default_hidden = true;
        self
    }

    /// Overrides whether users may resize this column.
    pub fn resizable(mut self, enabled: bool) -> Self {
        self.resizable = Some(enabled);
        self
    }

    /// Overrides whether users may drag-reorder this column.
    pub fn movable(mut self, enabled: bool) -> Self {
        self.movable = Some(enabled);
        self
    }

    /// Overrides whether cells in this column are selectable.
    pub fn selectable(mut self, enabled: bool) -> Self {
        self.selectable = Some(enabled);
        self
    }

    /// Overrides single-line ellipsis truncation for this column.
    pub fn ellipsis(mut self, enabled: bool) -> Self {
        self.ellipsis = Some(enabled);
        self
    }

    /// Includes this column in global quick-search matching.
    pub fn searchable(mut self) -> Self {
        self.searchable = true;
        self
    }

    /// Overrides the semantic [`DisplayPreset`] for this column.
    pub fn display(mut self, preset: DisplayPreset) -> Self {
        self.display = preset;
        self
    }

    /// Marks this column sortable using natural comparison on its cell text.
    pub fn sortable_natural(mut self) -> Self {
        let cell = self.cell.clone();
        self.sort = Some(Arc::new(move |row| {
            let text = cell(row).text;
            if text.is_empty() {
                SortValue::None
            } else {
                SortValue::Natural(text)
            }
        }));
        self
    }

    /// Marks this column sortable using a custom typed [`SortValue`] extractor.
    pub fn sortable_by(mut self, f: impl Fn(&T) -> SortValue + Send + Sync + 'static) -> Self {
        self.sort = Some(Arc::new(f));
        self
    }

    /// Disables sorting on this column.
    pub fn unsortable(mut self) -> Self {
        self.sort = None;
        self
    }

    /// Adds a case-insensitive substring text filter backed by the column's cell text.
    pub fn filter_text(mut self) -> Self {
        let cell = self.cell.clone();
        self.filter = Some((
            FilterKind::Text,
            Arc::new(move |row| FilterDatum::Text(cell(row).text)),
        ));
        self
    }

    /// Adds a multi-select enum / faceted checkbox filter.
    pub fn filter_enum(
        mut self,
        options: Vec<FilterOption>,
        extractor: impl Fn(&T) -> String + Send + Sync + 'static,
    ) -> Self {
        self.filter = Some((
            FilterKind::Enum { options },
            Arc::new(move |row| FilterDatum::Enum(extractor(row))),
        ));
        self
    }

    /// Adds a multi-tag enum filter (a row matches if any extracted tag is selected).
    pub fn filter_tags(
        mut self,
        options: Vec<FilterOption>,
        extractor: impl Fn(&T) -> Vec<String> + Send + Sync + 'static,
    ) -> Self {
        self.filter = Some((
            FilterKind::Enum { options },
            Arc::new(move |row| FilterDatum::Tags(extractor(row))),
        ));
        self
    }

    /// Adds an inclusive numeric range filter.
    pub fn filter_number_range(
        mut self,
        unit: Option<String>,
        extractor: impl Fn(&T) -> Option<f64> + Send + Sync + 'static,
    ) -> Self {
        self.filter = Some((
            FilterKind::NumberRange { unit },
            Arc::new(move |row| match extractor(row) {
                Some(v) => FilterDatum::Number(v),
                None => FilterDatum::None,
            }),
        ));
        self
    }

    /// Adds an inclusive Unix timestamp range filter.
    pub fn filter_time_range(
        mut self,
        extractor: impl Fn(&T) -> Option<i64> + Send + Sync + 'static,
    ) -> Self {
        self.filter = Some((
            FilterKind::TimeRange,
            Arc::new(move |row| match extractor(row) {
                Some(ts) => FilterDatum::Timestamp(ts),
                None => FilterDatum::None,
            }),
        ));
        self
    }

    /// Excludes this column from generated Detail Sheets.
    pub fn hide_in_detail(mut self) -> Self {
        self.detail = DetailPlacement::Hidden;
        self
    }

    /// Uses a custom label for this column in generated Detail Sheets.
    pub fn detail_label(mut self, label: impl Into<String>) -> Self {
        self.detail = DetailPlacement::Labeled(label.into());
        self
    }

    /// Whether this column has a sort extractor.
    pub fn is_sortable(&self) -> bool {
        self.sort.is_some()
    }

    /// Filter descriptor kind, if this column is filterable.
    pub fn filter_kind(&self) -> Option<&FilterKind> {
        self.filter.as_ref().map(|(kind, _)| kind)
    }

    /// Evaluates the structured [`CellContent`] for `row`.
    pub fn cell_of(&self, row: &T) -> CellContent {
        (self.cell)(row)
    }

    /// Evaluates the [`SortValue`] for `row` (`SortValue::None` if unsortable).
    pub fn sort_value_of(&self, row: &T) -> SortValue {
        match &self.sort {
            Some(f) => f(row),
            None => SortValue::None,
        }
    }

    /// Evaluates the [`FilterDatum`] for `row` (`FilterDatum::None` if unfilterable).
    pub fn filter_datum_of(&self, row: &T) -> FilterDatum {
        match &self.filter {
            Some((_, f)) => f(row),
            None => FilterDatum::None,
        }
    }

    /// Whether this column requires a custom cell renderer rather than native text.
    pub fn needs_custom_cell(&self) -> bool {
        matches!(
            self.display,
            DisplayPreset::Badge | DisplayPreset::StatusWithSecondary | DisplayPreset::Custom(_)
        )
    }
}
