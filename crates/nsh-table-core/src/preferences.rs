//! Schema-evolution-safe column preferences (`order`, `visibility`, `widths`).

pub(crate) mod layout;

use std::collections::{BTreeMap, HashMap};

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
        layout::defaults(columns)
    }

    /// Reconciles persisted preferences against an evolved schema:
    /// - Drops obsolete/deleted column keys and duplicate entries.
    /// - Appends newly added schema columns in definition order.
    /// - Preserves hidden columns' relative positions.
    /// - Enforces zone invariants (`Left` -> `None` -> `Right`).
    /// - Guarantees at least one visible column.
    pub fn reconcile(&self, columns: &[ColumnDescriptor]) -> Self {
        layout::reconcile(columns, self, self.order.iter().map(String::as_str))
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
        self.change_visibility(key, None)
    }

    /// Sets explicit visibility for `key`, respecting the `>= 1` visible invariant.
    pub fn set_visible(&mut self, key: &str, visible: bool) -> bool {
        self.change_visibility(key, Some(visible))
    }

    fn change_visibility(&mut self, key: &str, requested: Option<bool>) -> bool {
        let Some(&current) = self.visibility.get(key) else {
            return false;
        };
        let next = requested.unwrap_or(!current);
        if current == next || (!next && !self.can_hide(key)) {
            return false;
        }
        *self.visibility.get_mut(key).expect("key checked above") = next;
        true
    }

    fn can_hide(&self, key: &str) -> bool {
        // Keep the two-slot guard even for partial orders. Repeated occurrences
        // of the target share one flag, so none can keep the table visible.
        let mut visible = self.order.iter().filter(|k| self.is_visible(k));
        match visible.next() {
            None => false,
            Some(first) if first == key => visible.any(|other| other != key),
            Some(_) => visible.next().is_some(),
        }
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
        if delta.unsigned_abs() > 8 && columns.iter().all(|c| c.fixed == ColumnPin::None) {
            let target = pos.saturating_add_signed(delta).min(self.order.len() - 1);
            return self.move_to(pos, target);
        }
        let pin = pin_of(columns, key);
        // Keyboard moves normally need only the immediate neighbor. Build a
        // borrowed index only for longer scans, including unnormalized orders.
        let mut index = None;
        let mut scanned = 0;
        let mut same_zone = |&i: &usize| {
            if scanned == 8 && columns.len() > 16 {
                let mut pins = HashMap::with_capacity(columns.len());
                for column in columns {
                    pins.entry(column.key.as_str()).or_insert(column.fixed);
                }
                index = Some(pins);
            }
            scanned += 1;
            let other = self.order[i].as_str();
            match &index {
                Some(pins) => pins.get(other).copied().unwrap_or_default() == pin,
                None => pin_of(columns, other) == pin,
            }
        };
        let steps = delta.unsigned_abs();
        let target = if delta < 0 {
            (0..pos).rev().filter(&mut same_zone).take(steps).last()
        } else {
            (pos + 1..self.order.len())
                .filter(same_zone)
                .take(steps)
                .last()
        };
        let Some(target) = target else {
            return false;
        };
        self.move_to(pos, target)
    }

    fn move_to(&mut self, pos: usize, target: usize) -> bool {
        match pos.cmp(&target) {
            std::cmp::Ordering::Less => self.order[pos..=target].rotate_left(1),
            std::cmp::Ordering::Greater => self.order[target..=pos].rotate_right(1),
            std::cmp::Ordering::Equal => return false,
        }
        true
    }

    /// Merges a visible-only order (for example from a drag-reorder event) back
    /// into the full `order` while keeping hidden columns anchored in place.
    pub fn apply_visible_order(&mut self, visible_keys: &[String], columns: &[ColumnDescriptor]) {
        let mut original = self.order.iter();
        let mut visible = visible_keys.iter().map(String::as_str);
        let order = std::iter::from_fn(|| {
            for key in original.by_ref() {
                if !self.is_visible(key) {
                    return Some(key.as_str());
                }
                if let Some(next) = visible.next() {
                    return Some(next);
                }
            }
            visible.next()
        });
        *self = layout::reconcile(columns, self, order);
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
