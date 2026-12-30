//! Stable grouping of a snapshot's currently displayed or loaded rows.
//!
//! This module does not filter, sort, paginate, register columns, or build a tree.
//! Groups follow the first occurrence of each business key in
//! [`TableSnapshot::visible_indices`]; members keep their snapshot order. A client
//! page is grouped only within that page. A manual/server window is grouped only
//! within its loaded rows: counts and folds are **not server-global aggregates**.
//!
//! Business rows are borrowed, never copied, and need not implement `Clone`.
//! Callers own expansion state and may keep it across newly evaluated snapshots.
//!
//! ```
//! use nsh_table_core::{ProcessingMode, TableSchema, TableState, evaluate};
//! use nsh_table_core::group::{GroupedSnapshot, Expansion, GroupItem};
//!
//! let rows = vec![("west", 2_u32), ("east", 4), ("west", 6)];
//! let schema = TableSchema::builder(|row: &(&str, u32)| row.1.to_string()).build();
//! let snapshot = evaluate(&schema, &rows, &TableState::default(), ProcessingMode::Client);
//! let grouped = GroupedSnapshot::new(&rows, &snapshot, |row| row.0)?;
//! assert_eq!(grouped.groups()[0].count(), 2);
//! assert_eq!(grouped.groups()[0].fold(0, |sum, member| sum + member.row.1), 8);
//! let mut expansion = Expansion::default();
//! expansion.set_expanded("west", false);
//! assert_eq!(grouped.items(&expansion).count(), 3); // Two headers and one east row.
//! # Ok::<(), nsh_table_core::group::GroupError>(())
//! ```

use std::{
    borrow::Borrow,
    collections::{HashMap, HashSet, hash_map::Entry},
    error::Error,
    fmt,
    hash::Hash,
};

use crate::model::TableSnapshot;

/// An invalid source index in the supplied snapshot.
///
/// No partial grouping is returned. Index validation finishes before the business
/// key accessor runs. Index validation cannot detect a reordered or replaced
/// slice of the same length; always use the slice that produced the snapshot.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct GroupError {
    /// Position within `snapshot.visible_indices` of the invalid entry.
    pub snapshot_index: usize,
    /// Source index that could not be resolved in the supplied slice.
    pub source_index: usize,
    /// Length of the supplied business-row slice.
    pub rows_len: usize,
}

impl fmt::Display for GroupError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(
            f,
            "snapshot entry {} refers to source index {} outside {} rows",
            self.snapshot_index, self.source_index, self.rows_len
        )
    }
}

impl Error for GroupError {}

/// A borrowed business row and its original snapshot coordinates.
#[derive(Debug)]
pub struct GroupRow<'a, T> {
    /// Business row in the input slice, not a formatted or cloned representation.
    pub row: &'a T,
    /// Index into the original input slice; never includes a server offset.
    pub source_index: usize,
    /// Position within `TableSnapshot::visible_indices`, before grouping.
    pub snapshot_index: usize,
    /// Original logical table position, including a manual/server offset.
    ///
    /// `None` if addition overflows or the position lies outside the snapshot's
    /// logical extent. Group headers have no original logical table position.
    pub logical_position: Option<usize>,
}

/// One business key and its borrowed rows in their original snapshot order.
#[derive(Debug)]
pub struct Group<'a, T, K> {
    key: K,
    rows: Vec<GroupRow<'a, T>>,
}

impl<'a, T, K> Group<'a, T, K> {
    /// Returns the business key supplied by the grouping accessor.
    pub fn key(&self) -> &K {
        &self.key
    }

    /// Returns the number of members, regardless of expansion state.
    ///
    /// This is a count of displayed/loaded rows, not of unloaded server results
    /// or rows on other client pages.
    pub fn count(&self) -> usize {
        self.rows.len()
    }

    /// Returns members with direct access to business rows and source indices.
    pub fn rows(&self) -> &[GroupRow<'a, T>] {
        &self.rows
    }

    /// Aggregates business rows in snapshot order, including collapsed members.
    ///
    /// The application supplies the accumulator and typed value accessor; this
    /// module never parses cell text. Missing values, non-finite numbers,
    /// overflow, precision, and units are policies of the supplied closure.
    /// For example, sum integers with `|sum, member| sum + member.row.amount`, or
    /// use an `Option`/`Result` accumulator to propagate a missing value/error.
    pub fn fold<A>(&self, initial: A, fold: impl FnMut(A, &GroupRow<'a, T>) -> A) -> A {
        self.rows.iter().fold(initial, fold)
    }
}

/// Stable groups over exactly the rows named by an existing snapshot.
///
/// The result borrows business rows but owns keys and coordinate metadata. It
/// does not borrow or modify the snapshot, schema, table state, or expansion
/// state. Neither rows nor keys need `Clone`.
#[derive(Debug)]
pub struct GroupedSnapshot<'a, T, K> {
    groups: Vec<Group<'a, T, K>>,
}

impl<'a, T, K: Eq + Hash> GroupedSnapshot<'a, T, K> {
    /// Groups `snapshot.visible_indices` using an application-defined key.
    ///
    /// The accessor runs once per visible entry after all indices are checked.
    /// Group order is first appearance, not key ordering or hash iteration order.
    /// Duplicate source indices, if supplied, remain duplicate members.
    ///
    /// # Errors
    ///
    /// Returns [`GroupError`] for the first source index outside `rows`.
    /// Always supply the original slice used to evaluate the snapshot: changed
    /// contents of an in-bounds slice cannot be detected from indices alone.
    pub fn new(
        rows: &'a [T],
        snapshot: &TableSnapshot,
        mut key: impl FnMut(&'a T) -> K,
    ) -> Result<Self, GroupError> {
        for (snapshot_index, &source_index) in snapshot.visible_indices.iter().enumerate() {
            if source_index >= rows.len() {
                return Err(GroupError {
                    snapshot_index,
                    source_index,
                    rows_len: rows.len(),
                });
            }
        }
        let total = snapshot.visible_indices.len();
        // Keep the initial guess small: a large window can have just one key.
        let initial = total.min(16).min(2048 / size_of::<(K, usize)>());
        // Require more evidence for a larger window. A short burst of new
        // keys near the beginning need not represent the rest of the rows.
        let sample = (total / 16).max(64);
        let mut keys = HashMap::with_capacity(initial);
        let mut members: Vec<Vec<GroupRow<'a, T>>> = Vec::with_capacity(initial);
        for (snapshot_index, &source_index) in snapshot.visible_indices.iter().enumerate() {
            // Every source index has been validated against this immutable slice.
            let row = &rows[source_index];
            let group_index = match keys.entry(key(row)) {
                Entry::Occupied(entry) => *entry.get(),
                Entry::Vacant(entry) => {
                    let index = members.len();
                    members.push(Vec::new());
                    entry.insert(index);
                    // Estimate once, only for dense keys. Bound the requested
                    // entry payload; the hash table rounds its own capacity.
                    if members.len() == sample && snapshot_index < sample * 6 {
                        let seen = snapshot_index + 1;
                        let extra = (total - seen).saturating_mul(sample) / seen;
                        keys.reserve(extra.min((2 * 1024 * 1024) / size_of::<(K, usize)>()));
                    }
                    index
                }
            };
            members[group_index].push(GroupRow {
                row,
                source_index,
                snapshot_index,
                logical_position: snapshot
                    .data_start
                    .checked_add(snapshot_index)
                    .filter(|&position| position < snapshot.row_count),
            });
        }
        // First occurrence already assigned a dense index to every distinct
        // key. Move keys into those slots without sorting or cloning them.
        let mut ordered_keys: Vec<_> = (0..members.len()).map(|_| None).collect();
        for (key, index) in keys {
            ordered_keys[index] = Some(key);
        }
        let groups = ordered_keys
            .into_iter()
            .zip(members)
            .map(|(key, rows)| Group {
                key: key.expect("each group has one key"),
                rows,
            })
            .collect();
        Ok(Self { groups })
    }

    /// Returns groups in stable first-occurrence order.
    pub fn groups(&self) -> &[Group<'a, T, K>] {
        &self.groups
    }

    /// Lazily emits each header followed by its members only when expanded.
    ///
    /// These are local grouped output positions, not server scroll coordinates.
    /// A collapsed header keeps its full member count and can still be folded.
    /// Newly encountered keys are expanded by default.
    pub fn items<'s>(
        &'s self,
        expansion: &'s Expansion<K>,
    ) -> impl Iterator<Item = GroupItem<'s, T, K>> + 's {
        self.groups.iter().flat_map(move |group| {
            let expanded = expansion.is_expanded(group.key());
            std::iter::once(GroupItem::Header {
                key: group.key(),
                count: group.count(),
                expanded,
            })
            .chain(
                group
                    .rows
                    .iter()
                    .take(if expanded { group.count() } else { 0 })
                    .map(|member| GroupItem::Row {
                        key: group.key(),
                        row: member.row,
                        source_index: member.source_index,
                        snapshot_index: member.snapshot_index,
                        logical_position: member.logical_position,
                    }),
            )
        })
    }
}

/// One item in a local grouped rendering sequence.
#[derive(Debug)]
pub enum GroupItem<'a, T, K> {
    /// A synthetic group header, always present even when collapsed.
    Header {
        /// Business key, suitable for stable group identity.
        key: &'a K,
        /// Count of displayed/loaded members, not a server-global count.
        count: usize,
        /// Whether members follow this header.
        expanded: bool,
    },
    /// An expanded member, borrowing the original business row.
    Row {
        /// Business key of the containing group.
        key: &'a K,
        /// Original business row.
        row: &'a T,
        /// Index in the input slice, without the server offset.
        source_index: usize,
        /// Original position within the snapshot's visible index vector.
        snapshot_index: usize,
        /// Original logical position; not the position in this grouped sequence.
        logical_position: Option<usize>,
    },
}

/// Caller-owned expansion state keyed by business identity.
///
/// All keys are expanded by default; only collapsed keys are retained. Reuse the
/// state across filtering, sorting, and page changes to preserve collapsed keys.
/// It stores no rows or groups and may retain keys absent from the current page.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Expansion<K: Eq + Hash> {
    collapsed: HashSet<K>,
}

impl<K: Eq + Hash> Default for Expansion<K> {
    fn default() -> Self {
        Self {
            collapsed: HashSet::new(),
        }
    }
}

impl<K: Eq + Hash> Expansion<K> {
    /// Returns whether a key is expanded, including unknown keys by default.
    ///
    /// Borrowed queries are supported, e.g. `&str` for owned `String` keys.
    pub fn is_expanded<Q: Eq + Hash + ?Sized>(&self, key: &Q) -> bool
    where
        K: Borrow<Q>,
    {
        !self.collapsed.contains(key)
    }

    /// Sets expansion for a key without requiring it to exist in this snapshot.
    pub fn set_expanded(&mut self, key: K, expanded: bool) {
        if expanded {
            self.collapsed.remove(&key);
        } else {
            self.collapsed.insert(key);
        }
    }

    /// Toggles a key and returns its new expanded state.
    pub fn toggle(&mut self, key: K) -> bool {
        if self.collapsed.remove(&key) {
            true
        } else {
            self.collapsed.insert(key);
            false
        }
    }

    /// Expands all keys and forgets retained collapsed identities.
    pub fn clear(&mut self) {
        self.collapsed.clear();
    }
}
