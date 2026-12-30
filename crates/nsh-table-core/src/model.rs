//! Headless table evaluation separating state from optional client-side row processing.

mod filtering;

use std::ops::Range;

use filtering::RowFilter;

use crate::{
    filter::{FacetMap, FilterState},
    preferences::ColumnPreferences,
    schema::TableSchema,
    selection::{CheckState, RowSelectionState},
    sort::SortingState,
};

/// Whether filtering, faceting, sorting, and pagination run in memory or externally.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ProcessingMode {
    /// Filter, facet, sort, and optionally paginate rows in memory.
    Client,
    /// Server or external query layer owns filtering, sorting, and pagination.
    Manual {
        /// Total rows reported by the server across all pages.
        total_rows: usize,
        /// Starting data offset of the supplied slice (maps to `DataTable.dataStart`).
        data_start: usize,
    },
}

/// Optional page window over matched rows.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub struct PaginationState {
    /// Zero-based current page index.
    pub page_index: usize,
    /// Number of rows per page (clamped to at least 1).
    pub page_size: usize,
}

impl PaginationState {
    /// Creates a new pagination state starting on page `0` with `page_size.max(1)`.
    pub fn new(page_size: usize) -> Self {
        Self {
            page_index: 0,
            page_size: page_size.max(1),
        }
    }

    /// Returns total page count for `total_rows` (at least `1`).
    pub fn page_count(&self, total_rows: usize) -> usize {
        if total_rows == 0 {
            1
        } else {
            total_rows.div_ceil(self.page_size.max(1))
        }
    }

    /// Normalizes a restored page size and clamps the index to the last page.
    pub fn clamp(&mut self, total_rows: usize) {
        self.page_size = self.page_size.max(1);
        let last = self.page_count(total_rows).saturating_sub(1);
        if self.page_index > last {
            self.page_index = last;
        }
    }

    fn range(mut self, total_rows: usize) -> Range<usize> {
        self.clamp(total_rows);
        let start = self.page_index * self.page_size;
        start..start.saturating_add(self.page_size).min(total_rows)
    }

    // While the final count is unknown, retain only the most recent page up to
    // the requested one. Out-of-range requests then naturally get the last page.
    fn collect_matches(self, mut indices: impl Iterator<Item = usize>) -> (usize, Vec<usize>) {
        let size = self.page_size.max(1);
        let end = self.page_index.saturating_add(1).saturating_mul(size);
        let mut page = Vec::new();
        let mut count = 0;
        for index in indices.by_ref().take(end) {
            if page.len() == size {
                page.clear();
            }
            page.push(index);
            count += 1;
        }
        (count + indices.count(), page)
    }
}

/// Distinguishes a genuinely empty dataset from a filtered-empty view.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum EmptyKind {
    /// At least one row is visible.
    NonEmpty,
    /// The underlying dataset itself contains zero rows.
    EmptyDataset,
    /// Rows exist, but active filters exclude all of them.
    FilteredEmpty,
}

/// Combined serializable and inspectable table state.
#[derive(Debug, Clone, Default, PartialEq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub struct TableState {
    /// Column order, visibility, and user-resized widths.
    pub columns: ColumnPreferences,
    /// Active single- or multi-column sorting specification.
    pub sorting: SortingState,
    /// Global search query and per-column filter constraints.
    pub filters: FilterState,
    /// Stable domain-ID multi-row selection.
    pub selection: RowSelectionState,
    /// Optional client-side pagination window.
    pub pagination: Option<PaginationState>,
}

/// Derived view snapshot produced by [`evaluate`].
#[derive(Debug, Clone, PartialEq)]
pub struct TableSnapshot {
    /// Indexes into the input `rows` slice for the rows to render now.
    pub visible_indices: Vec<usize>,
    /// Domain IDs corresponding 1:1 with `visible_indices`.
    pub visible_ids: Vec<String>,
    /// Total rows in the raw dataset (or server total in [`ProcessingMode::Manual`]).
    pub total_rows: usize,
    /// Rows matching active filters before pagination slicing.
    pub filtered_rows: usize,
    /// Logical scroll extent: this page's length in client mode, or the full
    /// result count for a manually supplied window.
    pub row_count: usize,
    /// Cross-filtered facets (populated in [`ProcessingMode::Client`]).
    pub facets: FacetMap,
    /// Tri-state header checkbox state for the currently visible rows.
    pub select_all_state: CheckState,
    /// Two-tier empty-state classification.
    pub empty_kind: EmptyKind,
    /// Starting row offset for virtualized / windowed renderers.
    pub data_start: usize,
}

impl TableSnapshot {
    fn loaded_index(&self, row: usize) -> Option<usize> {
        if row >= self.row_count {
            return None;
        }
        row.checked_sub(self.data_start)
    }

    /// Resolves a logical position into the slice passed to [`evaluate`].
    /// Client pages use page-local positions; manual windows use absolute ones.
    /// Never retain this index across updates: retain the row ID instead.
    pub fn source_index_at(&self, row: usize) -> Option<usize> {
        self.visible_indices.get(self.loaded_index(row)?).copied()
    }

    /// Resolves a logical row position to its domain ID. Unloaded rows of a
    /// manual window have no ID, even if their position is inside `row_count`.
    pub fn row_id_at(&self, row: usize) -> Option<&str> {
        self.visible_ids
            .get(self.loaded_index(row)?)
            .map(String::as_str)
    }
}

/// Evaluates `rows` against `schema`, `state`, and `mode`.
pub fn evaluate<T: 'static>(
    schema: &TableSchema<T>,
    rows: &[T],
    state: &TableState,
    mode: ProcessingMode,
) -> TableSnapshot {
    match mode {
        ProcessingMode::Manual {
            total_rows,
            data_start,
        } => {
            // A shrinking result can leave a stale tail in the supplied batch.
            // It must not participate in select-all or row actions.
            let rows = &rows[..rows.len().min(total_rows.saturating_sub(data_start))];
            let visible_indices: Vec<usize> = (0..rows.len()).collect();
            let visible_ids: Vec<String> = rows.iter().map(|r| schema.row_id_of(r)).collect();
            let select_all_state = state.selection.header_state(&visible_ids);
            let empty_kind = if total_rows > 0 || !rows.is_empty() {
                EmptyKind::NonEmpty
            } else if state.filters.is_active() {
                EmptyKind::FilteredEmpty
            } else {
                EmptyKind::EmptyDataset
            };
            TableSnapshot {
                visible_indices,
                visible_ids,
                total_rows,
                filtered_rows: total_rows,
                row_count: total_rows,
                facets: FacetMap::new(),
                select_all_state,
                empty_kind,
                data_start,
            }
        }
        ProcessingMode::Client => evaluate_client(schema, rows, state),
    }
}

fn evaluate_client<T: 'static>(
    schema: &TableSchema<T>,
    rows: &[T],
    state: &TableState,
) -> TableSnapshot {
    let total_rows = rows.len();

    let mut filter = RowFilter::new(schema, &state.filters);
    let (filtered_rows, visible_indices) = if let Some(order) = state.sorting.resolve(schema) {
        let (count, mut matched) = filter.indices(rows, None);
        if count > 1 {
            let window = state.pagination.map_or(0..count, |page| page.range(count));
            order.sort_window(rows, &mut matched, window.clone());
            if window.len() < count {
                matched = matched[window].to_vec();
            }
        }
        (count, matched)
    } else {
        filter.indices(rows, state.pagination)
    };

    let visible_ids: Vec<String> = visible_indices
        .iter()
        .map(|&i| schema.row_id_of(&rows[i]))
        .collect();
    let select_all_state = state.selection.header_state(&visible_ids);
    let empty_kind = if total_rows == 0 {
        EmptyKind::EmptyDataset
    } else if filtered_rows == 0 {
        EmptyKind::FilteredEmpty
    } else {
        EmptyKind::NonEmpty
    };

    TableSnapshot {
        row_count: visible_indices.len(),
        visible_indices,
        visible_ids,
        total_rows,
        filtered_rows,
        facets: filter.finish(),
        select_all_state,
        empty_kind,
        data_start: 0,
    }
}
