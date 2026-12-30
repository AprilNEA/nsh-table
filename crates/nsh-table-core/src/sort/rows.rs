//! Resolve sortable columns once and order the rows needed for a client page.

use std::{cmp::Ordering, ops::Range};

use super::{SortDirection, SortValue, SortingState};
use crate::{column::ColumnDef, schema::TableSchema};

type SortColumn<'a, T> = (&'a ColumnDef<T>, SortDirection);
type KeyedRow = (usize, SortValue);

pub(crate) struct ResolvedSort<'a, T> {
    primary: SortColumn<'a, T>,
    secondary: Vec<SortColumn<'a, T>>,
}

impl SortingState {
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

impl<T: 'static> ResolvedSort<'_, T> {
    /// `matched` starts in source order. Only positions inside `window` are
    /// needed after this call, but a tie can extend across either page edge.
    pub(crate) fn sort_window(&self, rows: &[T], matched: &mut [usize], window: Range<usize>) {
        let mut keys = Vec::with_capacity(matched.len());
        let mut groups = Vec::new();
        let mut children = Vec::new();
        let columns = std::iter::once(self.primary).chain(self.secondary.iter().copied());
        for (level, (column, direction)) in columns.enumerate() {
            let root = (level == 0).then_some(0..matched.len());
            for group in root.into_iter().chain(groups.drain(..)) {
                let indices = &mut matched[group.clone()];
                // Release the preceding group's owned strings before extracting
                // the next key. Don't retain a matrix of rows × sort columns.
                keys.clear();
                if level == 0 {
                    keys.extend(indices.iter().map(|&i| (i, column.sort_value_of(&rows[i]))));
                } else if !cache_secondary(&mut keys, indices, rows, column) {
                    order_uncached(indices, rows, &self.secondary[level - 1..]);
                    continue;
                }
                let start = window.start.saturating_sub(group.start);
                let end = window.end.min(group.end) - group.start;
                if level == self.secondary.len() {
                    order_final_key(&mut keys, direction, start..end);
                    for (dst, key) in indices[start..end].iter_mut().zip(&keys[start..end]) {
                        *dst = key.0;
                    }
                } else {
                    keys.sort_by(|a, b| direction.apply(a.1.cmp_asc(&b.1)));
                    // Include every member of each boundary tie, even if it
                    // currently falls outside the requested page.
                    let equal = |a: &KeyedRow, b: &KeyedRow| a.1.cmp_asc(&b.1) == Ordering::Equal;
                    let left = keys[..start].partition_point(|key| !equal(key, &keys[start]));
                    let right = end + keys[end..].partition_point(|key| equal(key, &keys[end - 1]));
                    for (dst, key) in indices[left..right].iter_mut().zip(&keys[left..right]) {
                        *dst = key.0;
                    }
                    // Equality must use the comparator: NaNs are tied, but
                    // negative and positive zero are not.
                    let mut offset = group.start + left;
                    for tie in keys[left..right].chunk_by(equal) {
                        let end = offset + tie.len();
                        if tie.len() > 1 {
                            children.push(offset..end);
                        }
                        offset = end;
                    }
                }
            }
            if children.is_empty() {
                break;
            }
            std::mem::swap(&mut groups, &mut children);
        }
    }
}

// Bound the extra retained text per tie group. Count capacity, not length:
// an extractor can return a short string with a large backing allocation.
fn cache_secondary<T: 'static>(
    keys: &mut Vec<KeyedRow>,
    indices: &[usize],
    rows: &[T],
    column: &ColumnDef<T>,
) -> bool {
    const LIMIT: usize = 4 * 1024 * 1024;
    let mut used = 0;
    for &i in indices {
        let value = column.sort_value_of(&rows[i]);
        if let SortValue::Text(text) | SortValue::Natural(text) = &value {
            used += text.capacity();
            // When a sample already predicts an oversized group, don't
            // allocate the rest of the budget just to discard it again.
            if used > LIMIT || (keys.len() == 15 && used > LIMIT * 16 / indices.len()) {
                keys.clear();
                return false;
            }
        }
        keys.push((i, value));
    }
    true
}

// Oversized text keys: compare the rest on demand rather than retaining
// a second copy of the whole text column. Stable sort preserves source ties.
fn order_uncached<T: 'static>(indices: &mut [usize], rows: &[T], columns: &[SortColumn<'_, T>]) {
    indices.sort_by(|&a, &b| {
        for &(column, direction) in columns {
            let order = column
                .sort_value_of(&rows[a])
                .cmp_asc(&column.sort_value_of(&rows[b]));
            if order != Ordering::Equal {
                return direction.apply(order);
            }
        }
        Ordering::Equal
    });
}

fn order_final_key(keys: &mut [KeyedRow], direction: SortDirection, window: Range<usize>) {
    let compare = |a: &KeyedRow, b: &KeyedRow| direction.apply(a.1.cmp_asc(&b.1));
    if window.len() > keys.len() / 8 || keys.len() < 64 || prefers_stable_sort(keys) {
        keys.sort_by(compare);
        return;
    }
    // The input order within this group is still the original source order.
    // The explicit tiebreaker makes even unstable partitioning stable for users.
    let stable = |a: &KeyedRow, b: &KeyedRow| compare(a, b).then_with(|| a.0.cmp(&b.0));
    let Range { start, end } = window;
    // Discard the larger outside partition first to reduce the second pass.
    if end <= keys.len() - start {
        keys.select_nth_unstable_by(end, stable);
        if start > 0 {
            keys[..end].select_nth_unstable_by(start - 1, stable);
        }
    } else {
        keys.select_nth_unstable_by(start - 1, stable);
        if end < keys.len() {
            keys[start..].select_nth_unstable_by(end - start, stable);
        }
    }
    keys[start..end].sort_unstable_by(stable);
}

// The standard stable sort exploits existing runs and low cardinality. A
// small sample chooses between equivalent algorithms, never the result order.
fn prefers_stable_sort(keys: &[KeyedRow]) -> bool {
    // Check across the group too: several sorted batches can have a sorted
    // prefix without being ordered with respect to one another.
    let sample = &keys[..16];
    let spread = keys.iter().step_by(keys.len() / 16).take(16);
    let asc = |a: &KeyedRow, b: &KeyedRow| a.1.cmp_asc(&b.1) != Ordering::Greater;
    let desc = |a: &KeyedRow, b: &KeyedRow| a.1.cmp_asc(&b.1) != Ordering::Less;
    if (sample.is_sorted_by(asc) && spread.clone().is_sorted_by(|a, b| asc(a, b)))
        || (sample.is_sorted_by(desc) && spread.is_sorted_by(|a, b| desc(a, b)))
    {
        return true;
    }
    let first = &sample[0].1;
    let mut rest = sample
        .iter()
        .filter(|(_, key)| first.cmp_asc(key) != Ordering::Equal);
    let Some((_, second)) = rest.next() else {
        return true;
    };
    rest.all(|(_, key)| second.cmp_asc(key) == Ordering::Equal)
}
