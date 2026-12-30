//! One query's resolved filters and cross-filtered accumulators. No row cache
//! survives the evaluation, even if the next dataset has the same IDs.

use crate::{
    column::ColumnDef,
    filter::{ColumnFacet, Constraint, FacetMap, FilterDatum, FilterKind, FilterState, TextQuery},
    schema::TableSchema,
};

use super::PaginationState;

pub(super) struct RowFilter<'a, T> {
    search: Option<Search<'a, T>>,
    // A failed non-faceted filter excludes the row from every facet.
    required: Vec<(&'a ColumnDef<T>, Constraint<'a>)>,
    active: Vec<ActiveFacet<'a, T>>,
    passive: Vec<Facet<'a, T>>,
}

struct Search<'a, T> {
    query: TextQuery<'a>,
    columns: Vec<&'a ColumnDef<T>>,
    // filter_text() uses the same primary text as cell_of().
    shared: Vec<(&'a ColumnDef<T>, TextQuery<'a>)>,
}

impl<T: 'static> Search<'_, T> {
    fn matches(&self, row: &T) -> bool {
        let mut found = false;
        for (column, required) in &self.shared {
            let cell = column.cell_of(row);
            // A previous global hit does not waive other column filters.
            if found {
                if !required.contains(cell.text) {
                    return false;
                }
                continue;
            }
            let (passes, primary_hit) = required.match_both(&self.query, cell.text);
            if !passes {
                return false;
            }
            found = primary_hit || cell.secondary.is_some_and(|s| self.query.contains(s));
        }
        found
            || self.columns.iter().any(|col| {
                let cell = col.cell_of(row);
                self.query.contains(cell.text)
                    || cell.secondary.is_some_and(|s| self.query.contains(s))
            })
    }
}

struct Facet<'a, T> {
    column: &'a ColumnDef<T>,
    summary: ColumnFacet,
}

struct ActiveFacet<'a, T> {
    facet: Facet<'a, T>,
    filter: Constraint<'a>,
    datum: FilterDatum,
}

impl<'a, T: 'static> RowFilter<'a, T> {
    pub(super) fn new(schema: &'a TableSchema<T>, state: &'a FilterState) -> Self {
        let mut plan = Self {
            search: TextQuery::new(&state.search).map(|query| Search {
                query,
                columns: Vec::new(),
                shared: Vec::new(),
            }),
            required: Vec::new(),
            active: Vec::new(),
            passive: Vec::new(),
        };
        let searchable_any = plan.search.is_some() && schema.columns().iter().any(|c| c.searchable);
        for column in schema.columns() {
            let filter = state.columns.get(&column.key).and_then(Constraint::new);
            if let Some(search) = &mut plan.search
                && (!searchable_any || column.searchable)
            {
                if matches!(column.filter_kind(), Some(FilterKind::Text))
                    && let Some(Constraint::Text(query)) = filter
                {
                    search.shared.push((column, query));
                    continue;
                }
                search.columns.push(column);
            }
            let Some(facet) = Facet::new(column) else {
                if let Some(filter) = filter {
                    plan.required.push((column, filter));
                }
                continue;
            };
            if let Some(filter) = filter {
                plan.active.push(ActiveFacet {
                    facet,
                    filter,
                    datum: FilterDatum::None,
                });
            } else {
                plan.passive.push(facet);
            }
        }
        plan
    }

    pub(super) fn indices(
        &mut self,
        rows: &[T],
        page: Option<PaginationState>,
    ) -> (usize, Vec<usize>) {
        if self.search.is_none() && self.required.is_empty() && self.active.is_empty() {
            // With no constraints the result size is known. Only actual facets
            // require a scan; a plain page never allocates a full index vector.
            for facet in &mut self.passive {
                facet.observe_all(rows);
            }
            let range = page.map_or(0..rows.len(), |page| page.range(rows.len()));
            return (rows.len(), range.collect());
        }
        let matches = (0..rows.len()).filter(|&i| self.matches(&rows[i]));
        if let Some(page) = page {
            page.collect_matches(matches)
        } else {
            let matched: Vec<_> = matches.collect();
            (matched.len(), matched)
        }
    }

    fn matches(&mut self, row: &T) -> bool {
        if self
            .search
            .as_ref()
            .is_some_and(|search| !search.matches(row))
        {
            return false;
        }
        if !self
            .required
            .iter()
            .all(|(col, constraint)| constraint.matches_owned(col.filter_datum_of(row)))
        {
            return false;
        }
        if !self.matches_facets(row) {
            return false;
        }
        for facet in &mut self.passive {
            facet.add(facet.column.filter_datum_of(row));
        }
        true
    }

    fn matches_facets(&mut self, row: &T) -> bool {
        // A single facet always excludes its own constraint from its bounds or counts.
        if let [only] = self.active.as_mut_slice() {
            let datum = only.facet.column.filter_datum_of(row);
            let matches = only.filter.matches(&datum);
            only.facet.add(datum);
            return matches;
        }
        // A row failing two constraints cannot qualify even if we remove one.
        // With one failure it contributes only to that column's own facet.
        let mut failed = None;
        for (i, active) in self.active.iter_mut().enumerate() {
            active.datum = active.facet.column.filter_datum_of(row);
            if !active.filter.matches(&active.datum) && failed.replace(i).is_some() {
                return false;
            }
        }
        if let Some(i) = failed {
            self.active[i].record();
            return false;
        }
        for active in &mut self.active {
            active.record();
        }
        true
    }

    pub(super) fn finish(self) -> FacetMap {
        self.passive
            .into_iter()
            .chain(self.active.into_iter().map(|a| a.facet))
            .filter_map(|facet| {
                let present = match &facet.summary {
                    ColumnFacet::Counts(_) => true,
                    ColumnFacet::NumberBounds { min, max } => min <= max,
                    ColumnFacet::TimeBounds { start, end } => start <= end,
                };
                present.then(|| (facet.column.key.clone(), facet.summary))
            })
            .collect()
    }
}

impl<T> ActiveFacet<'_, T> {
    fn record(&mut self) {
        self.facet
            .add(std::mem::replace(&mut self.datum, FilterDatum::None));
    }
}

impl<'a, T: 'static> Facet<'a, T> {
    fn new(column: &'a ColumnDef<T>) -> Option<Self> {
        let summary = match column.filter_kind()? {
            FilterKind::Text => return None,
            FilterKind::Enum { options } => {
                ColumnFacet::Counts(options.iter().map(|opt| (opt.value.clone(), 0)).collect())
            }
            FilterKind::NumberRange { .. } => ColumnFacet::NumberBounds {
                min: f64::INFINITY,
                max: f64::NEG_INFINITY,
            },
            FilterKind::TimeRange => ColumnFacet::TimeBounds {
                start: i64::MAX,
                end: i64::MIN,
            },
        };
        Some(Self { column, summary })
    }

    // With no active constraints, dispatch once per column rather than once
    // per row. Numeric and timestamp scans need only two running bounds.
    fn observe_all(&mut self, rows: &[T]) {
        match self.summary {
            ColumnFacet::NumberBounds { mut min, mut max } => {
                for row in rows {
                    if let FilterDatum::Number(n) = self.column.filter_datum_of(row)
                        && !n.is_nan()
                    {
                        min = min.min(n);
                        max = max.max(n);
                    }
                }
                self.summary = ColumnFacet::NumberBounds { min, max };
            }
            ColumnFacet::TimeBounds { mut start, mut end } => {
                for row in rows {
                    if let FilterDatum::Timestamp(ts) = self.column.filter_datum_of(row) {
                        start = start.min(ts);
                        end = end.max(ts);
                    }
                }
                self.summary = ColumnFacet::TimeBounds { start, end };
            }
            ColumnFacet::Counts(_) => {
                for row in rows {
                    self.add(self.column.filter_datum_of(row));
                }
            }
        }
    }
}

impl<T> Facet<'_, T> {
    fn add(&mut self, datum: FilterDatum) {
        match (&mut self.summary, datum) {
            (ColumnFacet::Counts(counts), FilterDatum::Enum(value) | FilterDatum::Text(value)) => {
                *counts.entry(value).or_default() += 1;
            }
            (ColumnFacet::Counts(counts), FilterDatum::Tags(mut tags)) => {
                // Each option represents the number of matching rows, even when
                // an extractor returns the same tag more than once in a row.
                tags.sort_unstable();
                tags.dedup();
                for tag in tags {
                    *counts.entry(tag).or_default() += 1;
                }
            }
            (ColumnFacet::NumberBounds { min, max }, FilterDatum::Number(n)) if !n.is_nan() => {
                *min = min.min(n);
                *max = max.max(n);
            }
            (ColumnFacet::TimeBounds { start, end }, FilterDatum::Timestamp(ts)) => {
                *start = (*start).min(ts);
                *end = (*end).max(ts);
            }
            _ => {}
        }
    }
}
