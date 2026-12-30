//! Sorting state and comparison utilities (single- and multi-column sorting,
//! human-friendly natural string comparison, and typed sort keys).

use std::cmp::Ordering;

use crate::{column::ColumnDef, schema::TableSchema};

/// Direction of a column sort.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub enum SortDirection {
    /// Smallest first (`A -> Z`, `0 -> 9`).
    Asc,
    /// Largest first (`Z -> A`, `9 -> 0`).
    Desc,
}

impl SortDirection {
    /// Applies this direction to an ascending [`Ordering`].
    pub fn apply(self, ord: Ordering) -> Ordering {
        match self {
            Self::Asc => ord,
            Self::Desc => ord.reverse(),
        }
    }

    /// Flips ascending <-> descending.
    pub fn flip(self) -> Self {
        match self {
            Self::Asc => Self::Desc,
            Self::Desc => Self::Asc,
        }
    }
}

/// One column in a [`SortingState`], ordered by priority (first entry wins).
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub struct SortEntry {
    /// Column key.
    pub key: String,
    /// Sort direction for this column.
    pub direction: SortDirection,
}

impl SortEntry {
    /// Creates an ascending sort entry for `key`.
    pub fn asc(key: impl Into<String>) -> Self {
        Self {
            key: key.into(),
            direction: SortDirection::Asc,
        }
    }

    /// Creates a descending sort entry for `key`.
    pub fn desc(key: impl Into<String>) -> Self {
        Self {
            key: key.into(),
            direction: SortDirection::Desc,
        }
    }
}

/// Single- or multi-column sort specification.
///
/// Single-column toggles cycle `None -> Asc -> Desc -> None`; multi-column mode
/// keeps existing entries and appends or cycles `key` by priority.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub struct SortingState {
    /// Active sort entries ordered from highest priority (index `0`) to lowest.
    pub entries: Vec<SortEntry>,
}

impl SortingState {
    /// Creates an empty (unsorted) state.
    pub fn new() -> Self {
        Self::default()
    }

    /// Creates a state sorted by a single column.
    pub fn single(key: impl Into<String>, direction: SortDirection) -> Self {
        Self {
            entries: vec![SortEntry {
                key: key.into(),
                direction,
            }],
        }
    }

    /// Returns `true` when no sort entries are active.
    pub fn is_empty(&self) -> bool {
        self.entries.is_empty()
    }

    /// Returns the primary (highest-priority) sort entry, if any.
    pub fn primary(&self) -> Option<&SortEntry> {
        self.entries.first()
    }

    /// Returns the active direction for `key`, if sorted by it.
    pub fn direction_of(&self, key: &str) -> Option<SortDirection> {
        self.entries
            .iter()
            .find(|e| e.key == key)
            .map(|e| e.direction)
    }

    /// Returns the zero-based priority index (`0` = primary) of `key`.
    pub fn priority_of(&self, key: &str) -> Option<usize> {
        self.entries.iter().position(|e| e.key == key)
    }

    /// Cycles `key` through `None -> Asc -> Desc -> None`.
    ///
    /// When `multi` is `false`, replaces all other sort entries.
    /// When `multi` is `true`, keeps existing entries and cycles or appends `key`.
    pub fn toggle(&mut self, key: &str, multi: bool) {
        if !multi {
            match self.primary() {
                Some(entry) if entry.key == key => match entry.direction {
                    SortDirection::Asc => self.entries = vec![SortEntry::desc(key)],
                    SortDirection::Desc => self.entries.clear(),
                },
                _ => self.entries = vec![SortEntry::asc(key)],
            }
            return;
        }

        if let Some(pos) = self.entries.iter().position(|e| e.key == key) {
            match self.entries[pos].direction {
                SortDirection::Asc => self.entries[pos].direction = SortDirection::Desc,
                SortDirection::Desc => {
                    self.entries.remove(pos);
                }
            }
        } else {
            self.entries.push(SortEntry::asc(key));
        }
    }

    /// Replaces the state with a single column sort (or clears when `None`).
    pub fn set_single(&mut self, entry: Option<SortEntry>) {
        self.entries.clear();
        if let Some(entry) = entry {
            self.entries.push(entry);
        }
    }

    /// Clears all sort entries.
    pub fn clear(&mut self) {
        self.entries.clear();
    }

    pub(crate) fn resolve<'a, T: 'static>(
        &self,
        schema: &'a TableSchema<T>,
    ) -> Option<ResolvedSort<'a, T>> {
        let mut columns = self.entries.iter().filter_map(|entry| {
            let column = schema.column(&entry.key)?;
            column.is_sortable().then_some((column, entry.direction))
        });
        Some(ResolvedSort {
            primary: columns.next()?,
            secondary: columns.collect(),
        })
    }
}

pub(crate) struct ResolvedSort<'a, T> {
    primary: (&'a ColumnDef<T>, SortDirection),
    secondary: Vec<(&'a ColumnDef<T>, SortDirection)>,
}

impl<T: 'static> ResolvedSort<'_, T> {
    pub(crate) fn sort_matches(&self, rows: &[T], matched: &mut [usize]) {
        let (primary, direction) = self.primary;
        // Only retain keys for matching rows during this sort. Stable sorting keeps
        // input order for ties; secondary accessors run only for tied primary keys.
        let mut keyed: Vec<_> = matched
            .iter()
            .map(|&i| (i, primary.sort_value_of(&rows[i])))
            .collect();
        keyed.sort_by(|(a, left), (b, right)| {
            direction.apply(left.cmp_asc(right)).then_with(|| {
                for &(column, dir) in &self.secondary {
                    let order = dir.apply(
                        column
                            .sort_value_of(&rows[*a])
                            .cmp_asc(&column.sort_value_of(&rows[*b])),
                    );
                    if order != Ordering::Equal {
                        return order;
                    }
                }
                Ordering::Equal
            })
        });
        for (index, (source, _)) in matched.iter_mut().zip(keyed) {
            *index = source;
        }
    }
}

/// Typed sort key returned by column sort extractors.
#[derive(Debug, Clone, PartialEq)]
pub enum SortValue {
    /// Missing / null value (sorts last in ascending order).
    None,
    /// Exact integer (timestamps, counts, statuses, IDs).
    Int(i64),
    /// Floating-point metric (CPU %, latency ms, prices); `NaN` sorts last.
    Float(f64),
    /// Boolean (`false < true`).
    Bool(bool),
    /// Natural human-sorted text (`"host-2" < "host-10"`).
    Natural(String),
    /// Case-insensitive lexicographical text.
    Text(String),
}

impl SortValue {
    /// Compares two sort values in ascending order, placing `None` and `NaN` last.
    pub fn cmp_asc(&self, other: &Self) -> Ordering {
        match (self, other) {
            (Self::None, Self::None) => Ordering::Equal,
            (Self::None, _) => Ordering::Greater,
            (_, Self::None) => Ordering::Less,
            (Self::Int(a), Self::Int(b)) => a.cmp(b),
            (Self::Float(a), Self::Float(b)) => cmp_f64(*a, *b),
            (Self::Int(a), Self::Float(b)) => cmp_f64(*a as f64, *b),
            (Self::Float(a), Self::Int(b)) => cmp_f64(*a, *b as f64),
            (Self::Bool(a), Self::Bool(b)) => a.cmp(b),
            (Self::Natural(a), Self::Natural(b)) => natural_cmp(a, b),
            (Self::Text(a), Self::Text(b)) => cmp_ascii_ci(a, b),
            (a, b) => natural_cmp(&a.as_fallback_text(), &b.as_fallback_text()),
        }
    }

    fn as_fallback_text(&self) -> String {
        match self {
            Self::None => String::new(),
            Self::Int(v) => v.to_string(),
            Self::Float(v) => v.to_string(),
            Self::Bool(v) => v.to_string(),
            Self::Natural(s) | Self::Text(s) => s.clone(),
        }
    }
}

fn cmp_f64(a: f64, b: f64) -> Ordering {
    match (a.is_nan(), b.is_nan()) {
        (true, true) => Ordering::Equal,
        (true, false) => Ordering::Greater,
        (false, true) => Ordering::Less,
        (false, false) => a.total_cmp(&b),
    }
}

fn cmp_ascii_ci(a: &str, b: &str) -> Ordering {
    a.bytes()
        .map(|c| c.to_ascii_lowercase())
        .cmp(b.bytes().map(|c| c.to_ascii_lowercase()))
        .then_with(|| a.cmp(b))
}

/// Human-friendly, allocation-free natural string comparison.
///
/// Compares ASCII case-insensitively while ordering embedded unsigned integer
/// runs by numeric value (`"host-2" < "host-10"`), supporting arbitrary digit lengths.
pub fn natural_cmp(a: &str, b: &str) -> Ordering {
    let (ab, bb) = (a.as_bytes(), b.as_bytes());
    let (mut i, mut j) = (0usize, 0usize);

    while i < ab.len() && j < bb.len() {
        if ab[i].is_ascii_digit() && bb[j].is_ascii_digit() {
            let a_start = i;
            while i < ab.len() && ab[i].is_ascii_digit() {
                i += 1;
            }
            let b_start = j;
            while j < bb.len() && bb[j].is_ascii_digit() {
                j += 1;
            }
            let a_num = &ab[a_start..i];
            let b_num = &bb[b_start..j];
            let a_trim = trim_leading_zeros(a_num);
            let b_trim = trim_leading_zeros(b_num);
            let ord = a_trim
                .len()
                .cmp(&b_trim.len())
                .then_with(|| a_trim.cmp(b_trim))
                .then_with(|| a_num.len().cmp(&b_num.len()));
            if ord != Ordering::Equal {
                return ord;
            }
        } else {
            let ca = ab[i].to_ascii_lowercase();
            let cb = bb[j].to_ascii_lowercase();
            if ca != cb {
                return ca.cmp(&cb);
            }
            i += 1;
            j += 1;
        }
    }

    ab.len().cmp(&bb.len()).then_with(|| a.cmp(b))
}

fn trim_leading_zeros(digits: &[u8]) -> &[u8] {
    let first_nonzero = digits
        .iter()
        .position(|&b| b != b'0')
        .unwrap_or(digits.len());
    &digits[first_nonzero..]
}
