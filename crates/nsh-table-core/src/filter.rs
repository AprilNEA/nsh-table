//! Faceted filtering state, descriptors, and cross-filtered facet summaries.

use std::collections::{BTreeMap, BTreeSet};

/// Filter UI and schema kind derived from a column's filter definition.
#[derive(Debug, Clone, PartialEq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub enum FilterKind {
    /// Case-insensitive substring match.
    Text,
    /// Multi-select enum or checkbox chips (OR within a column, AND across columns).
    Enum {
        /// Optional preferred option order; discovered values append after these.
        options: Vec<FilterOption>,
    },
    /// Inclusive numeric range (`[min, max]`).
    NumberRange {
        /// Optional unit label for sliders or numeric range inputs.
        unit: Option<String>,
    },
    /// Inclusive Unix timestamp range in seconds (`[start, end]`).
    TimeRange,
}

/// One labeled option for an enum / faceted checkbox filter.
#[derive(Debug, Clone, PartialEq, Eq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub struct FilterOption {
    /// Canonical value matched against row data.
    pub value: String,
    /// Human-readable label shown in filter UI.
    pub label: String,
}

impl FilterOption {
    /// Creates an option with distinct `value` and display `label`.
    pub fn new(value: impl Into<String>, label: impl Into<String>) -> Self {
        Self {
            value: value.into(),
            label: label.into(),
        }
    }

    /// Creates an option whose display label equals its value.
    pub fn same(value: impl Into<String>) -> Self {
        let value = value.into();
        Self {
            label: value.clone(),
            value,
        }
    }
}

/// UI descriptor generated directly from a `TableSchema` for binding to filter chips,
/// sidebars, or command bars.
#[derive(Debug, Clone, PartialEq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub struct FilterField {
    /// Column key.
    pub key: String,
    /// Display label derived from the column title.
    pub label: String,
    /// Optional column description.
    pub description: Option<String>,
    /// Filter control kind.
    pub kind: FilterKind,
}

/// Active value of a single column filter.
#[derive(Debug, Clone, PartialEq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub enum FilterValue {
    /// Substring query.
    Text(String),
    /// Set of selected enum or tag values.
    Enum(BTreeSet<String>),
    /// Inclusive numeric bounds.
    NumberRange {
        /// Inclusive lower bound.
        min: Option<f64>,
        /// Inclusive upper bound.
        max: Option<f64>,
    },
    /// Inclusive Unix timestamp bounds (seconds).
    TimeRange {
        /// Inclusive start timestamp.
        start: Option<i64>,
        /// Inclusive end timestamp.
        end: Option<i64>,
    },
}

impl FilterValue {
    /// Returns whether this filter value imposes any constraint.
    pub fn is_active(&self) -> bool {
        match self {
            Self::Text(s) => !s.trim().is_empty(),
            Self::Enum(set) => !set.is_empty(),
            Self::NumberRange { min, max } => min.is_some() || max.is_some(),
            Self::TimeRange { start, end } => start.is_some() || end.is_some(),
        }
    }
}

/// Complete filter state: global quick-search query plus per-column filters.
#[derive(Debug, Clone, Default, PartialEq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub struct FilterState {
    /// Global quick-search query across searchable columns.
    pub search: String,
    /// Active per-column filters keyed by column key.
    pub columns: BTreeMap<String, FilterValue>,
}

impl FilterState {
    /// Creates an empty filter state.
    pub fn new() -> Self {
        Self::default()
    }

    /// Sets the global quick-search query.
    pub fn set_search(&mut self, query: impl Into<String>) {
        self.search = query.into();
    }

    /// Sets or clears a text substring filter for `key`.
    pub fn set_text(&mut self, key: impl Into<String>, query: impl Into<String>) {
        let key = key.into();
        let query = query.into();
        if query.trim().is_empty() {
            self.columns.remove(&key);
        } else {
            self.columns.insert(key, FilterValue::Text(query));
        }
    }

    /// Toggles one option in a multi-select enum column filter.
    pub fn toggle_enum(&mut self, key: impl Into<String>, value: impl Into<String>) {
        let key = key.into();
        let value = value.into();
        let entry = self
            .columns
            .entry(key.clone())
            .or_insert_with(|| FilterValue::Enum(BTreeSet::new()));
        if let FilterValue::Enum(set) = entry {
            if !set.remove(&value) {
                set.insert(value);
            }
            if set.is_empty() {
                self.columns.remove(&key);
            }
        } else {
            let mut set = BTreeSet::new();
            set.insert(value);
            self.columns.insert(key, FilterValue::Enum(set));
        }
    }

    /// Replaces the selected enum set for `key` (clearing when empty).
    pub fn set_enum(&mut self, key: impl Into<String>, values: impl IntoIterator<Item = String>) {
        let key = key.into();
        let set: BTreeSet<String> = values.into_iter().collect();
        if set.is_empty() {
            self.columns.remove(&key);
        } else {
            self.columns.insert(key, FilterValue::Enum(set));
        }
    }

    /// Sets or clears an inclusive numeric range filter for `key`.
    pub fn set_number_range(&mut self, key: impl Into<String>, min: Option<f64>, max: Option<f64>) {
        let key = key.into();
        if min.is_none() && max.is_none() {
            self.columns.remove(&key);
        } else {
            self.columns
                .insert(key, FilterValue::NumberRange { min, max });
        }
    }

    /// Sets or clears an inclusive timestamp range filter for `key`.
    pub fn set_time_range(&mut self, key: impl Into<String>, start: Option<i64>, end: Option<i64>) {
        let key = key.into();
        if start.is_none() && end.is_none() {
            self.columns.remove(&key);
        } else {
            self.columns
                .insert(key, FilterValue::TimeRange { start, end });
        }
    }

    /// Removes the filter on `key`, if any.
    pub fn remove(&mut self, key: &str) {
        self.columns.remove(key);
    }

    /// Clears both global search and all per-column filters.
    pub fn clear(&mut self) {
        self.search.clear();
        self.columns.clear();
    }

    /// Returns the number of active constraints (global search counts as 1 if non-empty).
    pub fn active_count(&self) -> usize {
        let search = usize::from(!self.search.trim().is_empty());
        search
            + self
                .columns
                .values()
                .filter(|value| value.is_active())
                .count()
    }

    /// Returns `true` if global search or any column filter is active.
    pub fn is_active(&self) -> bool {
        self.active_count() > 0
    }
}

/// Extracted filterable value for one row and column.
#[derive(Debug, Clone, PartialEq)]
pub enum FilterDatum {
    /// Missing / null value.
    None,
    /// Free-form text value.
    Text(String),
    /// Single discrete enum value.
    Enum(String),
    /// Multi-valued tags (matches if any tag matches the filter).
    Tags(Vec<String>),
    /// Numeric metric value.
    Number(f64),
    /// Unix timestamp in seconds.
    Timestamp(i64),
}

impl FilterDatum {
    /// Evaluates whether this datum satisfies `filter`.
    pub fn matches(&self, filter: &FilterValue) -> bool {
        match (self, filter) {
            (_, fv) if !fv.is_active() => true,
            (Self::None, _) => false,
            (Self::Text(text), FilterValue::Text(query))
            | (Self::Enum(text), FilterValue::Text(query)) => contains_ascii_ci(text, query.trim()),
            (Self::Tags(tags), FilterValue::Text(query)) => {
                let q = query.trim();
                tags.iter().any(|t| contains_ascii_ci(t, q))
            }
            (Self::Enum(val), FilterValue::Enum(selected))
            | (Self::Text(val), FilterValue::Enum(selected)) => selected.contains(val),
            (Self::Tags(tags), FilterValue::Enum(selected)) => {
                tags.iter().any(|t| selected.contains(t))
            }
            (Self::Number(v), FilterValue::NumberRange { min, max }) => {
                !v.is_nan() && min.is_none_or(|lo| *v >= lo) && max.is_none_or(|hi| *v <= hi)
            }
            (Self::Timestamp(ts), FilterValue::TimeRange { start, end }) => {
                start.is_none_or(|lo| *ts >= lo) && end.is_none_or(|hi| *ts <= hi)
            }
            _ => false,
        }
    }
}

/// Cross-filtered facet summary for one column (option counts or numeric/time bounds).
#[derive(Debug, Clone, PartialEq)]
pub enum ColumnFacet {
    /// Count per distinct enum/tag value among rows passing all *other* filters.
    /// A repeated tag in one row contributes only once to its count.
    Counts(BTreeMap<String, usize>),
    /// Observed `[min, max]` numeric range among rows passing all *other* filters.
    NumberBounds {
        /// Minimum observed value.
        min: f64,
        /// Maximum observed value.
        max: f64,
    },
    /// Observed `[start, end]` timestamp range among rows passing all *other* filters.
    TimeBounds {
        /// Earliest observed Unix timestamp.
        start: i64,
        /// Latest observed Unix timestamp.
        end: i64,
    },
}

/// Facets keyed by column `key`.
pub type FacetMap = BTreeMap<String, ColumnFacet>;

pub(crate) fn contains_ascii_ci(haystack: &str, needle: &str) -> bool {
    if needle.is_empty() {
        return true;
    }
    if haystack.is_ascii() && needle.is_ascii() {
        let h = haystack.as_bytes();
        let n = needle.as_bytes();
        if n.len() > h.len() {
            return false;
        }
        return h
            .windows(n.len())
            .any(|w| w.iter().zip(n).all(|(a, b)| a.eq_ignore_ascii_case(b)));
    }
    haystack.to_lowercase().contains(&needle.to_lowercase())
}
