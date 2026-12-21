//! Domain-ID multi-row selection with Shift-range selection and tri-state
//! select-all header status.

use std::collections::BTreeSet;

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
        let Some(target_idx) = ordered_ids.iter().position(|id| id.as_ref() == target_id) else {
            self.toggle(target_id);
            return;
        };
        let Some(anchor_idx) = self
            .anchor
            .as_deref()
            .and_then(|a| ordered_ids.iter().position(|id| id.as_ref() == a))
        else {
            self.toggle(target_id);
            return;
        };

        let (lo, hi) = if anchor_idx <= target_idx {
            (anchor_idx, target_idx)
        } else {
            (target_idx, anchor_idx)
        };
        let mark = !self.is_selected(target_id);
        for id in &ordered_ids[lo..=hi] {
            if mark {
                self.selected.insert(id.as_ref().to_owned());
            } else {
                self.selected.remove(id.as_ref());
            }
        }
        self.anchor = Some(target_id.to_owned());
    }

    /// Computes tri-state checkbox status over the currently visible row IDs.
    pub fn header_state<S: AsRef<str>>(&self, visible_ids: &[S]) -> CheckState {
        if self.selected.is_empty() {
            return CheckState::Unchecked;
        }
        let Some((first, rest)) = visible_ids.split_first() else {
            return CheckState::Unchecked;
        };
        let checked = self.is_selected(first.as_ref());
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
        if self.header_state(visible_ids) == CheckState::Checked {
            for id in visible_ids {
                self.selected.remove(id.as_ref());
            }
        } else {
            for id in visible_ids {
                self.selected.insert(id.as_ref().to_owned());
            }
        }
    }

    /// Drops selections whose IDs no longer exist in `existing_ids`.
    pub fn retain_existing<S: AsRef<str>>(&mut self, existing_ids: &[S]) {
        let valid: BTreeSet<&str> = existing_ids.iter().map(AsRef::as_ref).collect();
        self.selected.retain(|id| valid.contains(id.as_str()));
        if let Some(anchor) = &self.anchor
            && !valid.contains(anchor.as_str())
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
