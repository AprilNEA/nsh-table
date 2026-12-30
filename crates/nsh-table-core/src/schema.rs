//! Single-source-of-truth declarative [`TableSchema<T>`] and [`TableSchemaBuilder<T>`].

use std::sync::Arc;

use crate::{
    column::{ColumnDef, ColumnDefaults, DetailField, DetailPlacement, ResolvedColumnSpec},
    filter::FilterField,
    preferences::{ColumnDescriptor, ColumnPreferences, layout},
};

type RowIdExtractor<T> = Arc<dyn Fn(&T) -> String + Send + Sync>;

/// Complete single-source-of-truth schema for rows of type `T`.
pub struct TableSchema<T> {
    row_id: RowIdExtractor<T>,
    defaults: ColumnDefaults,
    columns: Vec<ColumnDef<T>>,
}

impl<T: 'static> TableSchema<T> {
    /// Starts building a schema with the given stable domain row-ID extractor.
    pub fn builder(row_id: impl Fn(&T) -> String + Send + Sync + 'static) -> TableSchemaBuilder<T> {
        TableSchemaBuilder {
            row_id: Arc::new(row_id),
            defaults: ColumnDefaults::default(),
            columns: Vec::new(),
        }
    }

    /// Returns the stable domain ID of `row`.
    pub fn row_id_of(&self, row: &T) -> String {
        (self.row_id)(row)
    }

    /// Returns all column definitions in schema definition order.
    pub fn columns(&self) -> &[ColumnDef<T>] {
        &self.columns
    }

    /// Returns the shared column layout defaults for this schema.
    pub fn defaults(&self) -> &ColumnDefaults {
        &self.defaults
    }

    /// Looks up a column definition by its unique `key`.
    pub fn column(&self, key: &str) -> Option<&ColumnDef<T>> {
        self.columns.iter().find(|c| c.key == key)
    }

    /// Lightweight descriptors used by [`ColumnPreferences::reconcile`].
    pub fn descriptors(&self) -> Vec<ColumnDescriptor> {
        self.columns
            .iter()
            .map(|c| ColumnDescriptor {
                key: c.key.clone(),
                default_hidden: c.default_hidden,
                fixed: c.fixed,
            })
            .collect()
    }

    /// Default [`ColumnPreferences`] derived from this schema.
    pub fn default_preferences(&self) -> ColumnPreferences {
        layout::defaults(&self.columns)
    }

    /// Reconciles persisted user preferences against this schema.
    pub fn reconcile_preferences(&self, saved: &ColumnPreferences) -> ColumnPreferences {
        layout::reconcile(&self.columns, saved, saved.order.iter().map(String::as_str))
    }

    /// Generates resolved column specs in **schema definition order** with
    /// visibility and user-resized widths applied. For a renderer whose order
    /// input is its definition key sequence, use [`Self::ordered_columns`].
    pub fn resolved_columns(&self, prefs: &ColumnPreferences) -> Vec<ResolvedColumnSpec> {
        self.columns
            .iter()
            .map(|col| {
                self.resolve_one(
                    col,
                    prefs.is_visible(&col.key),
                    prefs.widths.get(&col.key).copied(),
                )
            })
            .collect()
    }

    /// Generates resolved column specs in **user display order** (`prefs.order`),
    /// reconciled against this schema, hidden columns included. Useful for native
    /// column definitions, Column Chooser lists, narrow card views, and exports.
    pub fn ordered_columns(&self, prefs: &ColumnPreferences) -> Vec<ResolvedColumnSpec> {
        layout::arrange(&self.columns, prefs, prefs.order.iter().map(String::as_str))
            .into_iter()
            .map(|s| self.resolve_one(s.column, s.visible, layout::width(prefs, &s.column.key)))
            .collect()
    }

    /// Borrows visible definitions in reconciled display order. Resolve the
    /// list once per layout, then call [`ColumnDef::cell_of`] for each row to
    /// get full values without looking up column keys or parsing display text.
    /// Unlike [`Self::detail_fields`], this honors table visibility and uses
    /// column titles rather than separate detail labels.
    ///
    /// ```
    /// use nsh_table_core::{TableSchema, col};
    /// let schema = TableSchema::builder(|r: &String| r.clone())
    ///     .column(col::text("host", "Host", |r: &String| r.clone()))
    ///     .build();
    /// let columns = schema.visible_columns(&schema.default_preferences());
    /// let row = String::from("worker-2");
    /// let fields: Vec<_> = columns.iter()
    ///     .map(|c| (c.title.as_str(), c.cell_of(&row).text))
    ///     .collect();
    /// assert_eq!(fields, [("Host", row)]);
    /// ```
    pub fn visible_columns(&self, prefs: &ColumnPreferences) -> Vec<&ColumnDef<T>> {
        layout::arrange(&self.columns, prefs, prefs.order.iter().map(String::as_str))
            .into_iter()
            .filter(|s| s.visible)
            .map(|s| s.column)
            .collect()
    }

    /// Generates filter UI field descriptors directly from this schema.
    pub fn filter_fields(&self) -> Vec<FilterField> {
        self.columns
            .iter()
            .filter_map(|col| {
                let kind = col.filter_kind()?.clone();
                Some(FilterField {
                    key: col.key.clone(),
                    label: col.title.clone(),
                    description: col.description.clone(),
                    kind,
                })
            })
            .collect()
    }

    /// Projects a row into ordered Detail Sheet fields.
    pub fn detail_fields(&self, row: &T) -> Vec<DetailField> {
        self.columns
            .iter()
            .filter_map(|col| {
                let label = match &col.detail {
                    DetailPlacement::Hidden => return None,
                    DetailPlacement::Auto => col.title.clone(),
                    DetailPlacement::Labeled(custom) => custom.clone(),
                };
                Some(DetailField {
                    key: col.key.clone(),
                    label,
                    value: col.cell_of(row),
                    display: col.display.clone(),
                })
            })
            .collect()
    }

    fn resolve_one(
        &self,
        col: &ColumnDef<T>,
        visible: bool,
        width: Option<f32>,
    ) -> ResolvedColumnSpec {
        ResolvedColumnSpec {
            key: col.key.clone(),
            title: col.title.clone(),
            description: col.description.clone(),
            width: width.or(col.width).or(self.defaults.width),
            min_width: col.min_width.or(self.defaults.min_width),
            max_width: col.max_width.or(self.defaults.max_width),
            fit_padding: col.fit_padding.or(self.defaults.fit_padding),
            grow: col.grow,
            auto_fit: col.auto_fit,
            align: col.align,
            fixed: col.fixed,
            hidden: !visible,
            sortable: col.is_sortable(),
            resizable: col.resizable.or(self.defaults.resizable),
            movable: col.movable.or(self.defaults.movable),
            selectable: col.selectable,
            ellipsis: col.ellipsis.unwrap_or(self.defaults.ellipsis),
            display: col.display.clone(),
            needs_custom_cell: col.needs_custom_cell(),
        }
    }
}

/// Fluent builder for [`TableSchema<T>`].
pub struct TableSchemaBuilder<T> {
    row_id: RowIdExtractor<T>,
    defaults: ColumnDefaults,
    columns: Vec<ColumnDef<T>>,
}

impl<T: 'static> TableSchemaBuilder<T> {
    /// Overrides the shared [`ColumnDefaults`] applied across columns.
    pub fn defaults(mut self, defaults: ColumnDefaults) -> Self {
        self.defaults = defaults;
        self
    }

    /// Appends one column definition to the schema.
    pub fn column(mut self, col: ColumnDef<T>) -> Self {
        debug_assert!(
            !self.columns.iter().any(|c| c.key == col.key),
            "duplicate column key `{}`",
            col.key
        );
        self.columns.push(col);
        self
    }

    /// Appends multiple column definitions in order.
    pub fn columns(mut self, cols: impl IntoIterator<Item = ColumnDef<T>>) -> Self {
        for c in cols {
            self = self.column(c);
        }
        self
    }

    /// Finalizes the [`TableSchema<T>`].
    pub fn build(self) -> TableSchema<T> {
        TableSchema {
            row_id: self.row_id,
            defaults: self.defaults,
            columns: self.columns,
        }
    }
}
