//! Schema-evolution-safe column preferences (`order`, `visibility`, `widths`).

use std::collections::{BTreeMap, BTreeSet};

/// Lightweight metadata needed to reconcile persisted preferences against the current schema.
#[derive(Debug, Clone, PartialEq)]
pub struct ColumnDescriptor {
    /// Stable column key.
    pub key: String,
    /// Whether this column is hidden by default in the schema.
    pub default_hidden: bool,
    /// Pinning zone declared by the schema.
    pub fixed: ColumnPin,
}

/// Column pinning zone (`Left` -> `None` -> `Right`).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub enum ColumnPin {
    /// Scrolls horizontally with other unpinned columns.
    #[default]
    None,
    /// Pinned to the leading (left) edge.
    Left,
    /// Pinned to the trailing (right) edge.
    Right,
}

impl ColumnPin {
    /// Numeric zone rank enforcing `Left (0) < None (1) < Right (2)`.
    pub fn zone(self) -> u8 {
        match self {
            Self::Left => 0,
            Self::None => 1,
            Self::Right => 2,
        }
    }
}

/// Serializable user preferences for a table's columns.
#[derive(Debug, Clone, Default, PartialEq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub struct ColumnPreferences {
    /// Complete model order of column keys, including hidden columns.
    pub order: Vec<String>,
    /// Per-column visibility (`true` = visible, `false` = hidden).
    pub visibility: BTreeMap<String, bool>,
    /// User-adjusted column widths in points, keyed by column key.
    pub widths: BTreeMap<String, f32>,
}

impl ColumnPreferences {
    /// Builds default preferences directly from a schema's column descriptors.
    pub fn from_defaults(columns: &[ColumnDescriptor]) -> Self {
        let mut order: Vec<String> = columns.iter().map(|c| c.key.clone()).collect();
        sort_keys_by_zone(&mut order, columns);
        let mut visibility: BTreeMap<String, bool> = columns
            .iter()
            .map(|c| (c.key.clone(), !c.default_hidden))
            .collect();
        ensure_at_least_one_visible(&order, columns, &mut visibility);
        Self {
            order,
            visibility,
            widths: BTreeMap::new(),
        }
    }

    /// Reconciles persisted preferences against an evolved schema:
    /// - Drops obsolete/deleted column keys and duplicate entries.
    /// - Appends newly added schema columns in definition order.
    /// - Preserves hidden columns' relative positions.
    /// - Enforces zone invariants (`Left` -> `None` -> `Right`).
    /// - Guarantees at least one visible column.
    pub fn reconcile(&self, columns: &[ColumnDescriptor]) -> Self {
        let valid: BTreeSet<&str> = columns.iter().map(|c| c.key.as_str()).collect();
        let mut seen = BTreeSet::new();
        let mut order = Vec::with_capacity(columns.len());

        for key in &self.order {
            if valid.contains(key.as_str()) && seen.insert(key.clone()) {
                order.push(key.clone());
            }
        }
        for col in columns {
            if seen.insert(col.key.clone()) {
                order.push(col.key.clone());
            }
        }
        sort_keys_by_zone(&mut order, columns);

        let mut visibility = BTreeMap::new();
        for col in columns {
            let visible = self
                .visibility
                .get(&col.key)
                .copied()
                .unwrap_or(!col.default_hidden);
            visibility.insert(col.key.clone(), visible);
        }
        ensure_at_least_one_visible(&order, columns, &mut visibility);

        let widths = self
            .widths
            .iter()
            .filter(|(k, w)| valid.contains(k.as_str()) && w.is_finite() && **w > 0.0)
            .map(|(k, w)| (k.clone(), *w))
            .collect();

        Self {
            order,
            visibility,
            widths,
        }
    }

    /// Returns whether `key` is currently visible.
    pub fn is_visible(&self, key: &str) -> bool {
        self.visibility.get(key).copied().unwrap_or(true)
    }

    /// Returns currently visible column keys in display order.
    pub fn visible_order(&self) -> Vec<String> {
        self.order
            .iter()
            .filter(|k| self.is_visible(k))
            .cloned()
            .collect()
    }

    /// Returns the number of currently visible columns.
    pub fn visible_count(&self) -> usize {
        self.order.iter().filter(|k| self.is_visible(k)).count()
    }

    /// Toggles visibility of `key`, refusing to hide the last visible column.
    /// Returns `true` if visibility changed.
    pub fn toggle_visibility(&mut self, key: &str) -> bool {
        let Some(&currently_visible) = self.visibility.get(key) else {
            return false;
        };
        if currently_visible && self.visible_count() <= 1 {
            return false;
        }
        self.visibility.insert(key.to_owned(), !currently_visible);
        true
    }

    /// Sets explicit visibility for `key`, respecting the `>= 1` visible invariant.
    pub fn set_visible(&mut self, key: &str, visible: bool) -> bool {
        let Some(&currently_visible) = self.visibility.get(key) else {
            return false;
        };
        if currently_visible == visible {
            return false;
        }
        if !visible && self.visible_count() <= 1 {
            return false;
        }
        self.visibility.insert(key.to_owned(), visible);
        true
    }

    /// Moves `key` by `delta` steps (`-1` = earlier/up, `+1` = later/down)
    /// within its pin zone, for keyboard-accessible Column Chooser dialogs.
    pub fn move_by(&mut self, columns: &[ColumnDescriptor], key: &str, delta: isize) -> bool {
        if delta == 0 {
            return false;
        }
        let Some(pos) = self.order.iter().position(|k| k == key) else {
            return false;
        };
        let pin = pin_of(columns, key);
        let zone_indices: Vec<usize> = self
            .order
            .iter()
            .enumerate()
            .filter(|(_, k)| pin_of(columns, k) == pin)
            .map(|(i, _)| i)
            .collect();
        let Some(zone_pos) = zone_indices.iter().position(|&i| i == pos) else {
            return false;
        };
        let target_zone_pos = (zone_pos as isize + delta)
            .clamp(0, zone_indices.len().saturating_sub(1) as isize)
            as usize;
        if target_zone_pos == zone_pos {
            return false;
        }
        let target_pos = zone_indices[target_zone_pos];
        let moved = self.order.remove(pos);
        self.order.insert(target_pos, moved);
        true
    }

    /// Merges a visible-only order (for example from a drag-reorder event) back
    /// into the full `order` while keeping hidden columns anchored in place.
    pub fn apply_visible_order(&mut self, visible_keys: &[String], columns: &[ColumnDescriptor]) {
        let mut iter = visible_keys.iter();
        let mut next = Vec::with_capacity(self.order.len());
        let mut used = BTreeSet::new();

        for key in &self.order {
            if !self.is_visible(key) {
                next.push(key.clone());
                used.insert(key.clone());
            } else if let Some(v) = iter.next() {
                next.push(v.clone());
                used.insert(v.clone());
            }
        }
        for v in iter {
            if used.insert(v.clone()) {
                next.push(v.clone());
            }
        }
        self.order = next;
        *self = self.reconcile(columns);
    }

    /// Records a positive finite user-resized width for `key`.
    pub fn set_width(&mut self, key: impl Into<String>, width: f32) {
        if width.is_finite() && width > 0.0 {
            self.widths.insert(key.into(), width);
        }
    }

    /// Resets order, visibility, and widths back to schema defaults.
    pub fn reset(&mut self, columns: &[ColumnDescriptor]) {
        *self = Self::from_defaults(columns);
    }

    /// Returns whether current preferences differ from schema defaults.
    pub fn is_customized(&self, columns: &[ColumnDescriptor]) -> bool {
        *self != Self::from_defaults(columns)
    }
}

fn pin_of(columns: &[ColumnDescriptor], key: &str) -> ColumnPin {
    columns
        .iter()
        .find(|c| c.key == key)
        .map(|c| c.fixed)
        .unwrap_or(ColumnPin::None)
}

fn sort_keys_by_zone(order: &mut [String], columns: &[ColumnDescriptor]) {
    order.sort_by_key(|k| pin_of(columns, k).zone());
}

fn ensure_at_least_one_visible(
    order: &[String],
    columns: &[ColumnDescriptor],
    visibility: &mut BTreeMap<String, bool>,
) {
    if order.is_empty() {
        return;
    }
    let any_visible = order
        .iter()
        .any(|k| visibility.get(k).copied().unwrap_or(false));
    if any_visible {
        return;
    }
    if let Some(first_default) = columns.iter().find(|c| !c.default_hidden) {
        visibility.insert(first_default.key.clone(), true);
    } else if let Some(first) = order.first() {
        visibility.insert(first.clone(), true);
    }
}
