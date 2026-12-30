//! Sorting state and comparison utilities (single- and multi-column sorting,
//! human-friendly natural string comparison, and typed sort keys).

mod rows;

use std::cmp::Ordering;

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
    ///
    /// Integers and floats share a numeric order without rounding large integers.
    /// Negative zero precedes integer zero, which ties with positive zero. If a
    /// custom extractor mixes variants, the order is numbers, booleans, natural
    /// strings, lexical strings, NaNs, then missing values.
    pub fn cmp_asc(&self, other: &Self) -> Ordering {
        match (self, other) {
            (Self::None, Self::None) => Ordering::Equal,
            (Self::None, _) => Ordering::Greater,
            (_, Self::None) => Ordering::Less,
            (Self::Int(a), Self::Int(b)) => a.cmp(b),
            (Self::Float(a), Self::Float(b)) => cmp_f64(*a, *b),
            (Self::Int(a), Self::Float(b)) => cmp_int_float(*a, *b),
            (Self::Float(a), Self::Int(b)) => cmp_int_float(*b, *a).reverse(),
            (Self::Bool(a), Self::Bool(b)) => a.cmp(b),
            (Self::Natural(a), Self::Natural(b)) => natural_cmp(a, b),
            (Self::Text(a), Self::Text(b)) => cmp_ascii_ci(a, b),
            (a, b) => a.category().cmp(&b.category()),
        }
    }

    // Comparing unlike variants by their display strings can introduce cycles:
    // -2 < -1 numerically, but "-1" < "-2" under natural text ordering.
    fn category(&self) -> u8 {
        match self {
            Self::Float(n) if n.is_nan() => 4,
            Self::Int(_) | Self::Float(_) => 0,
            Self::Bool(_) => 1,
            Self::Natural(_) => 2,
            Self::Text(_) => 3,
            Self::None => 5,
        }
    }
}

fn cmp_int_float(integer: i64, float: f64) -> Ordering {
    // Check the half-open i64 range before casting: 2^63 rounds to i64::MAX
    // on a saturating cast, but must sort strictly after it.
    if float.is_nan() || float >= -(i64::MIN as f64) {
        return Ordering::Less;
    }
    if float < i64::MIN as f64 {
        return Ordering::Greater;
    }
    let truncated = float as i64;
    // The truncated part is exactly representable: outside ±2^53 the input
    // float was already integral. total_cmp also preserves the sign of zero.
    integer
        .cmp(&truncated)
        .then_with(|| (truncated as f64).total_cmp(&float))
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
    let (a, b) = (a.as_bytes(), b.as_bytes());
    let skip = shared_blocks(a, b);
    let (a, b) = (&a[skip..], &b[skip..]);
    a.iter()
        .map(u8::to_ascii_lowercase)
        .cmp(b.iter().map(u8::to_ascii_lowercase))
        .then_with(|| a.cmp(b))
}

// Skip only byte-identical blocks. A boundary may split a UTF-8 sequence,
// so the remaining comparison operates on bytes, not sliced strings.
fn shared_blocks(a: &[u8], b: &[u8]) -> usize {
    const BLOCK: usize = 32;
    let mut skip = 0;
    for (left, right) in a
        .as_chunks::<BLOCK>()
        .0
        .iter()
        .zip(b.as_chunks::<BLOCK>().0)
    {
        if left != right {
            break;
        }
        skip += BLOCK;
    }
    skip
}

/// Human-friendly, allocation-free natural string comparison.
///
/// Compares ASCII case-insensitively while ordering embedded unsigned integer
/// runs by numeric value (`"host-2" < "host-10"`), supporting arbitrary digit lengths.
pub fn natural_cmp(a: &str, b: &str) -> Ordering {
    let (ab, bb) = (a.as_bytes(), b.as_bytes());
    let mut prefix = shared_blocks(ab, bb);
    // Numeric magnitude and leading zeros depend on the entire digit run.
    while prefix > 0 && ab[prefix - 1].is_ascii_digit() {
        prefix -= 1;
    }
    let (mut i, mut j) = (prefix, prefix);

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
