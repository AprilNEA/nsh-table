//! Domain-ID multi-row selection with Shift-range selection and tri-state
//! select-all header status.

use std::collections::{BTreeSet, HashSet};

/// Checkbox header state for the currently visible rows.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum CheckState {
    /// No visible rows are selected.
    Unchecked,
    /// Some (but not all) visible rows are selected.
    Indeterminate,
    /// All visible rows are selected.
    Checked,
}

/// Multi-row selection keyed by stable domain row IDs.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub struct RowSelectionState {
    selected: BTreeSet<String>,
    anchor: Option<String>,
}

impl RowSelectionState {
    /// Creates an empty selection.
    pub fn new() -> Self {
        Self::default()
    }

    /// Returns whether `id` is currently selected.
    pub fn is_selected(&self, id: &str) -> bool {
        self.selected.contains(id)
    }

    /// Returns the total number of selected row IDs (including off-page selections).
    pub fn len(&self) -> usize {
        self.selected.len()
    }

    /// Returns `true` when no rows are selected.
    pub fn is_empty(&self) -> bool {
        self.selected.is_empty()
    }

    /// Iterates over all selected row IDs in deterministic sorted order.
    pub fn ids(&self) -> impl Iterator<Item = &str> {
        self.selected.iter().map(String::as_str)
    }

    /// Toggles `id` and records it as the new Shift-range anchor.
    /// Returns the new selected status of `id`.
    pub fn toggle(&mut self, id: impl Into<String>) -> bool {
        let id = id.into();
        let now_selected = if self.selected.remove(&id) {
            false
        } else {
            self.selected.insert(id.clone());
            true
        };
        self.anchor = Some(id);
        now_selected
    }

    /// Sets explicit selection state for `id` and updates the Shift-range anchor.
    pub fn set(&mut self, id: impl Into<String>, checked: bool) {
        let id = id.into();
        if checked {
            self.selected.insert(id.clone());
        } else {
            self.selected.remove(&id);
        }
        self.anchor = Some(id);
    }

    /// Shift-click range selection across `ordered_ids` from the last anchor to `target_id`.
    ///
    /// Selects the inclusive span `[anchor..=target]` if `target_id` was not yet
    /// selected (or unselects that span if `target_id` was selected), falling back
    /// to [`Self::toggle`] when no valid anchor exists in `ordered_ids`.
    pub fn select_range<S: AsRef<str>>(&mut self, ordered_ids: &[S], target_id: &str) {
        let index = |key: &str| ordered_ids.iter().position(|id| id.as_ref() == key);
        let Some(anchor_idx) = self.anchor.as_deref().and_then(index) else {
            self.toggle(target_id);
            return;
        };
        let Some(target_idx) = index(target_id) else {
            self.toggle(target_id);
            return;
        };

        let (lo, hi) = if anchor_idx <= target_idx {
            (anchor_idx, target_idx)
        } else {
            (target_idx, anchor_idx)
        };
        let span = &ordered_ids[lo..=hi];
        if self.is_selected(target_id) {
            self.unselect(span);
        } else {
            self.select(span);
        }
        self.anchor = Some(target_id.to_owned());
    }

    /// Computes tri-state checkbox status over the currently visible row IDs.
    pub fn header_state<S: AsRef<str>>(&self, visible_ids: &[S]) -> CheckState {
        if self.selected.is_empty() {
            return CheckState::Unchecked;
        }
        let Some((first, mut rest)) = visible_ids.split_first() else {
            return CheckState::Unchecked;
        };
        let checked = self.is_selected(first.as_ref());
        // A mixed page often resolves on its second row. Don't open a tree
        // range until two selected IDs have passed the ordinary check.
        if checked && let Some((second, tail)) = rest.split_first() {
            if !self.is_selected(second.as_ref()) {
                return CheckState::Indeterminate;
            }
            rest = &tail[self.selected_prefix(tail)..];
        }
        if rest
            .iter()
            .any(|id| self.is_selected(id.as_ref()) != checked)
        {
            CheckState::Indeterminate
        } else if checked {
            CheckState::Checked
        } else {
            CheckState::Unchecked
        }
    }

    /// Toggles all currently visible rows: if all are selected, unselects them;
    /// otherwise selects all visible rows while preserving off-page selections.
    pub fn toggle_all_visible<S: AsRef<str>>(&mut self, visible_ids: &[S]) {
        let prefix = self.selected_prefix(visible_ids);
        if prefix == self.selected.len() && prefix == visible_ids.len() {
            // The entire set matched distinct IDs in sequence. Unlike clear(),
            // unchecking the current page must keep the Shift anchor.
            self.selected.clear();
        } else if let Some(first) = visible_ids[prefix..]
            .iter()
            .position(|id| !self.is_selected(id.as_ref()))
        {
            self.select(&visible_ids[prefix + first..]);
        } else {
            self.unselect(visible_ids);
        }
    }

    // A page in ID order often follows the set exactly. Stop on the first
    // mismatch: a gap, duplicate or order change requires membership checks.
    fn selected_prefix<S: AsRef<str>>(&self, ids: &[S]) -> usize {
        use std::ops::Bound::{Included, Unbounded};

        if ids.len() < 32 || self.selected.len() < 32 {
            return 0;
        }
        let first = ids[0].as_ref();
        if first <= ids[1].as_ref() {
            let keys = self.selected.range::<str, _>((Included(first), Unbounded));
            ids.iter()
                .zip(keys)
                .take_while(|(id, key)| id.as_ref() == key.as_str())
                .count()
        } else {
            let keys = self.selected.range::<str, _>((Unbounded, Included(first)));
            ids.iter()
                .zip(keys.rev())
                .take_while(|(id, key)| id.as_ref() == key.as_str())
                .count()
        }
    }

    fn unselect<S: AsRef<str>>(&mut self, ids: &[S]) {
        for id in ids {
            self.selected.remove(id.as_ref());
        }
    }

    fn select<S: AsRef<str>>(&mut self, ids: &[S]) {
        if self.selected.is_empty() {
            // Small ranges cost less to insert directly than to buffer and sort.
            if ids.len() < 16 {
                self.selected
                    .extend(ids.iter().map(|id| id.as_ref().to_owned()));
            } else {
                self.selected = collect_ids(ids);
            }
            return;
        }
        // Borrow hits on nearly complete pages. When more than a quarter
        // of the prefix is new, avoid a second tree search on every insert.
        // Wait for three misses so one gap at the start stays inexpensive.
        let mut misses = 0;
        for (i, item) in ids.iter().enumerate() {
            let id = item.as_ref();
            if self.is_selected(id) {
                continue;
            }
            self.selected.insert(id.to_owned());
            misses += 1;
            if misses >= 3 && misses > (i + 1) / 4 {
                self.selected
                    .extend(ids[i + 1..].iter().map(|id| id.as_ref().to_owned()));
                break;
            }
        }
    }

    /// Drops selections and any Shift anchor absent from `existing_ids`.
    /// Pass the entire set of valid IDs, not just a filtered page or window.
    /// A row can remain the anchor even after it was unchecked.
    pub fn retain_existing<S: AsRef<str>>(&mut self, existing_ids: &[S]) {
        if existing_ids.is_empty() {
            self.clear();
            return;
        }
        if self.selected.len() <= 1 {
            let exists = |id: &str| existing_ids.iter().any(|v| v.as_ref() == id);
            self.retain_ids(exists);
            return;
        }
        // Sorted inputs can be intersected in order without an index.
        if existing_ids.iter().map(AsRef::as_ref).is_sorted() {
            let mut valid = existing_ids.iter().map(AsRef::as_ref).peekable();
            self.selected.retain(|id| {
                while valid.next_if(|&s| s < id.as_str()).is_some() {}
                valid.peek().copied() == Some(id.as_str())
            });
            if let Some(anchor) = &self.anchor
                && existing_ids
                    .binary_search_by(|id| id.as_ref().cmp(anchor))
                    .is_err()
            {
                self.anchor = None;
            }
            return;
        }
        // Track only requested keys for a sparse selection. Both sets borrow
        // their keys, and `found` borrows only from the caller's input.
        let valid: HashSet<&str> = if self.selected.len() < existing_ids.len() / 2 {
            let mut missing: HashSet<_> = self.ids().chain(self.anchor.as_deref()).collect();
            let mut found = HashSet::with_capacity(missing.len());
            for id in existing_ids {
                let id = id.as_ref();
                if missing.remove(id) {
                    if missing.is_empty() {
                        return;
                    }
                    found.insert(id);
                }
            }
            found
        } else {
            existing_ids.iter().map(AsRef::as_ref).collect()
        };
        self.retain_ids(|id| valid.contains(id));
    }

    fn retain_ids(&mut self, exists: impl Fn(&str) -> bool) {
        self.selected.retain(|id| exists(id));
        if let Some(anchor) = &self.anchor
            && !self.is_selected(anchor)
            && !exists(anchor)
        {
            self.anchor = None;
        }
    }

    /// Clears all selected rows and the Shift-range anchor.
    pub fn clear(&mut self) {
        self.selected.clear();
        self.anchor = None;
    }
}

// Sort and deduplicate borrowed IDs before copying any text. Grow the batch
// with the number of distinct keys, not the number of repeated inputs. For
// unique IDs the buffer grows eightfold, so earlier keys are rarely re-sorted.
fn collect_ids<S: AsRef<str>>(mut ids: &[S]) -> BTreeSet<String> {
    let mut keys = Vec::new();
    while !ids.is_empty() {
        let batch_size = keys.len().saturating_mul(7).max(256).min(ids.len());
        let (batch, rest) = ids.split_at(batch_size);
        keys.reserve_exact(batch_size);
        for key in batch.iter().map(AsRef::as_ref) {
            if keys.last() != Some(&key) {
                keys.push(key);
            }
        }
        keys.sort_unstable();
        keys.dedup();
        ids = rest;
    }
    keys.into_iter().map(str::to_owned).collect()
}
