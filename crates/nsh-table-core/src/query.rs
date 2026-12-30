//! Query snapshots and schema-aware saved views, independent of row selection.

use std::{
    collections::{BTreeSet, HashMap},
    fmt,
};

use crate::{
    column::ColumnDef,
    filter::{FilterKind, FilterState, FilterValue},
    model::{PaginationState, TableState},
    preferences::ColumnPreferences,
    schema::TableSchema,
    sort::SortingState,
};

/// Filters, sorting, and pagination without selection or column layout.
///
/// Deserialization does not validate against a schema. Use [`Self::restore`]
/// before applying untrusted or persisted queries.
#[derive(Debug, Clone, Default, PartialEq)]
#[non_exhaustive]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[cfg_attr(feature = "serde", serde(default))]
pub struct TableQuery {
    /// Global search and per-column constraints.
    pub filters: FilterState,
    /// Sort entries in priority order.
    pub sorting: SortingState,
    /// Optional page window; `None` disables pagination.
    pub pagination: Option<PaginationState>,
}

impl TableState {
    /// Copies the query without capturing selection, its anchor, or column layout.
    pub fn query(&self) -> TableQuery {
        TableQuery {
            filters: self.filters.clone(),
            sorting: self.sorting.clone(),
            pagination: self.pagination,
        }
    }

    /// Replaces only the query, preserving selection, its anchor, and column layout.
    ///
    /// This does not validate the query or reset its page index. Restore persisted
    /// queries through [`TableQuery::restore`] first.
    pub fn apply_query(&mut self, query: &TableQuery) {
        self.filters = query.filters.clone();
        self.sorting = query.sorting.clone();
        self.pagination = query.pagination;
    }
}

/// One repair or discarded setting found during schema-aware restoration.
///
/// Messages are intended for people, not as stable machine-readable error codes.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
#[non_exhaustive]
pub struct RestoreIssue {
    /// Setting location, including a column key or sort entry index when applicable.
    pub path: String,
    /// Human-readable explanation of the repair.
    pub message: String,
}

impl fmt::Display for RestoreIssue {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}: {}", self.path, self.message)
    }
}

/// A repaired query and all issues found while restoring it.
#[derive(Debug, Clone, Default, PartialEq)]
#[non_exhaustive]
pub struct QueryRestore {
    /// Query compatible with the supplied schema.
    pub query: TableQuery,
    /// Repairs in deterministic order; empty for a compatible query.
    pub issues: Vec<RestoreIssue>,
}

impl TableQuery {
    /// Restores this query against the current schema without modifying the input.
    ///
    /// Missing or unsortable columns are dropped; the first valid sort entry for
    /// each column wins. Filters must match the declared kind. Reversed numeric
    /// or timestamp ranges and non-finite numeric bounds are dropped, not swapped
    /// or widened. Enum values are preserved even when absent from declared options,
    /// because options can be discovered dynamically from rows.
    ///
    /// A zero page size becomes one. The page index is preserved because neither
    /// the schema nor a loaded page determines the full result count.
    pub fn restore<T: 'static>(&self, schema: &TableSchema<T>) -> QueryRestore {
        let mut query = Self {
            filters: FilterState {
                search: self.filters.search.clone(),
                ..FilterState::default()
            },
            sorting: SortingState::default(),
            pagination: self.pagination,
        };
        let find = column_lookup(self, schema);
        let mut issues = Vec::new();
        let mut seen = BTreeSet::new();
        query.sorting.entries = self
            .sorting
            .entries
            .iter()
            .enumerate()
            .filter_map(|(index, entry)| {
                let reason = match find(&entry.key) {
                    None => Some("column no longer exists; sort entry dropped"),
                    Some(col) if !col.is_sortable() => {
                        Some("column is no longer sortable; sort entry dropped")
                    }
                    Some(_) if !seen.insert(entry.key.as_str()) => {
                        Some("duplicate sort column; first valid entry kept")
                    }
                    Some(_) => None,
                };
                if let Some(reason) = reason {
                    issue(
                        &mut issues,
                        format!("sorting.entries[{index}] ({})", entry.key),
                        reason,
                    );
                    None
                } else {
                    Some(entry.clone())
                }
            })
            .collect();
        // Discard an incompatible filter before copying its potentially large
        // selection or text payload.
        let mut rejected = Vec::new();
        for (key, value) in &self.filters.columns {
            let reason = match find(key) {
                None => Some("column no longer exists; filter dropped"),
                Some(col) => match col.filter_kind() {
                    None => Some("column is no longer filterable; filter dropped"),
                    Some(kind) => filter_issue(kind, value),
                },
            };
            if let Some(reason) = reason {
                issue(&mut issues, format!("filters.columns[{key:?}]"), reason);
                rejected.push(key);
            }
        }
        if rejected.is_empty() {
            // Keep the existing B-tree shape for a compatible query.
            query.filters.columns = self.filters.columns.clone();
        } else if rejected.len() < self.filters.columns.len() {
            // Rejections follow the same sorted order as the source.
            let mut rejected = rejected.into_iter().peekable();
            for (key, value) in &self.filters.columns {
                if rejected.next_if_eq(&key).is_none() {
                    query.filters.columns.insert(key.clone(), value.clone());
                }
            }
        }
        if let Some(page) = &mut query.pagination
            && page.page_size == 0
        {
            page.page_size = 1;
            issue(
                &mut issues,
                "pagination.page_size",
                "zero page size replaced with one",
            );
        }
        QueryRestore { query, issues }
    }
}

// The index borrows only for this restoration. Resolve duplicate keys to
// the first definition, just like TableSchema::column on the direct path.
fn column_lookup<'a, T: 'static>(
    query: &'a TableQuery,
    schema: &'a TableSchema<T>,
) -> impl Fn(&str) -> Option<&'a ColumnDef<T>> + 'a {
    let columns = schema.columns();
    let sorts = &query.sorting.entries;
    let filters = &query.filters.columns;
    let count = sorts.len().saturating_add(filters.len());
    // Hashing the whole schema costs more than scanning small queries.
    let index = (count >= 48 && columns.len() >= 64).then(|| {
        let mut matches = HashMap::with_capacity(count.min(columns.len()));
        if count >= columns.len() {
            for column in columns {
                matches.entry(column.key.as_str()).or_insert(Some(column));
            }
        } else {
            // For sparse requests, index only the requested keys and stop
            // as soon as the last distinct key has a match.
            for key in sorts.iter().map(|s| &s.key).chain(filters.keys()) {
                matches.insert(key.as_str(), None);
            }
            let mut missing = matches.len();
            for column in columns {
                if let Some(slot) = matches.get_mut(column.key.as_str())
                    && slot.is_none()
                {
                    *slot = Some(column);
                    missing -= 1;
                    if missing == 0 {
                        break;
                    }
                }
            }
        }
        matches
    });
    move |key| match &index {
        Some(index) => index.get(key).copied().flatten(),
        None => schema.column(key),
    }
}

fn filter_issue(kind: &FilterKind, value: &FilterValue) -> Option<&'static str> {
    match (kind, value) {
        (FilterKind::Text, FilterValue::Text(_))
        | (FilterKind::Enum { .. }, FilterValue::Enum(_)) => None,
        (FilterKind::NumberRange { .. }, FilterValue::NumberRange { min, max }) => {
            if min.is_some_and(|v| !v.is_finite()) || max.is_some_and(|v| !v.is_finite()) {
                Some("non-finite numeric bound; filter dropped")
            } else if matches!((min, max), (Some(lo), Some(hi)) if lo > hi) {
                Some("reversed numeric range; filter dropped")
            } else {
                None
            }
        }
        (FilterKind::TimeRange, FilterValue::TimeRange { start, end }) => {
            if matches!((start, end), (Some(lo), Some(hi)) if lo > hi) {
                Some("reversed timestamp range; filter dropped")
            } else {
                None
            }
        }
        _ => Some("filter type does not match the current schema; filter dropped"),
    }
}

/// Persistable query and column preferences, never row selection or its anchor.
///
/// Applications own view names, storage, and schema versioning. Deserialization
/// only reads the record; [`Self::restore`] explicitly reconciles it with a schema.
#[derive(Debug, Clone, Default, PartialEq)]
#[non_exhaustive]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[cfg_attr(feature = "serde", serde(default))]
pub struct SavedView {
    /// Filters, sorting, and page window.
    pub query: TableQuery,
    /// Column order, visibility, and user widths.
    pub columns: ColumnPreferences,
}

/// A restored saved view and all repairs made to its query and column preferences.
#[derive(Debug, Clone, Default, PartialEq)]
#[non_exhaustive]
pub struct ViewRestore {
    /// View reconciled against the supplied schema.
    pub view: SavedView,
    /// Repairs in deterministic order; empty for an already reconciled view.
    pub issues: Vec<RestoreIssue>,
}

impl SavedView {
    /// Captures the query and column preferences without selection or its anchor.
    pub fn from_state(state: &TableState) -> Self {
        Self {
            query: state.query(),
            columns: state.columns.clone(),
        }
    }

    /// Reconciles a saved view against the current schema and reports all repairs.
    ///
    /// Query repair follows [`TableQuery::restore`]. Column repair uses the existing
    /// [`ColumnPreferences::reconcile`] policy: obsolete and duplicate keys are
    /// removed, new columns are appended, pin zones are enforced, invalid widths
    /// are dropped, and a nonempty schema keeps at least one visible column.
    pub fn restore<T: 'static>(&self, schema: &TableSchema<T>) -> ViewRestore {
        let QueryRestore { query, mut issues } = self.query.restore(schema);
        let columns = schema.reconcile_preferences(&self.columns);
        report_columns(&self.columns, &columns, &mut issues);
        ViewRestore {
            view: Self { query, columns },
            issues,
        }
    }

    /// Restores and applies the query and layout while preserving all row selection.
    ///
    /// The existing Shift-range anchor and off-page IDs are left unchanged. No
    /// loaded rows are required, and the input saved view is not modified.
    pub fn restore_into<T: 'static>(
        &self,
        schema: &TableSchema<T>,
        state: &mut TableState,
    ) -> ViewRestore {
        let restored = self.restore(schema);
        state.apply_query(&restored.view.query);
        state.columns = restored.view.columns.clone();
        restored
    }
}

fn issue(issues: &mut Vec<RestoreIssue>, path: impl Into<String>, message: impl Into<String>) {
    issues.push(RestoreIssue {
        path: path.into(),
        message: message.into(),
    });
}

fn report_columns(
    saved: &ColumnPreferences,
    restored: &ColumnPreferences,
    issues: &mut Vec<RestoreIssue>,
) {
    // Reconciliation emits each known key exactly once. An unchanged
    // sequence therefore has no duplicate or obsolete entries to report.
    if saved.order != restored.order {
        let mut seen = BTreeSet::new();
        for (index, key) in saved.order.iter().enumerate() {
            let reason = if !restored.visibility.contains_key(key) {
                Some("column no longer exists; order entry dropped")
            } else if !seen.insert(key.as_str()) {
                Some("duplicate column; order entry dropped")
            } else {
                None
            };
            if let Some(reason) = reason {
                issue(issues, format!("columns.order[{index}] ({key})"), reason);
            }
        }
        issue(
            issues,
            "columns.order",
            "column order reconciled with current schema columns and pin zones",
        );
    }
    if saved.visibility != restored.visibility {
        for (key, visible) in &saved.visibility {
            match restored.visibility.get(key) {
                None => issue(
                    issues,
                    format!("columns.visibility[{key:?}]"),
                    "column no longer exists; visibility dropped",
                ),
                Some(next) if next != visible => issue(
                    issues,
                    format!("columns.visibility[{key:?}]"),
                    "visibility repaired to keep at least one column visible",
                ),
                Some(_) => {}
            }
        }
        for key in restored.visibility.keys() {
            if !saved.visibility.contains_key(key) {
                issue(
                    issues,
                    format!("columns.visibility[{key:?}]"),
                    "missing visibility initialized from schema defaults and visible-column policy",
                );
            }
        }
    }
    // Reconciliation can drop widths but never inserts a width.
    if saved.widths.len() == restored.widths.len() {
        return;
    }
    for key in saved.widths.keys() {
        if !restored.widths.contains_key(key) {
            issue(
                issues,
                format!("columns.widths[{key:?}]"),
                "obsolete column or non-positive/non-finite width; width dropped",
            );
        }
    }
}
