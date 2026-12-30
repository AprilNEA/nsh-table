//! Reconcile borrowed schema entries before materializing any owned result.

use std::collections::{BTreeMap, HashMap};

use super::{ColumnDescriptor, ColumnPin, ColumnPreferences};
use crate::column::ColumnDef;

pub(crate) trait LayoutColumn {
    fn key(&self) -> &str;
    fn pin(&self) -> ColumnPin;
    fn default_hidden(&self) -> bool;
}

impl LayoutColumn for ColumnDescriptor {
    fn key(&self) -> &str {
        &self.key
    }
    fn pin(&self) -> ColumnPin {
        self.fixed
    }
    fn default_hidden(&self) -> bool {
        self.default_hidden
    }
}

impl<T> LayoutColumn for ColumnDef<T> {
    fn key(&self) -> &str {
        &self.key
    }
    fn pin(&self) -> ColumnPin {
        self.fixed
    }
    fn default_hidden(&self) -> bool {
        self.default_hidden
    }
}

pub(crate) struct Slot<'a, C> {
    pub(crate) column: &'a C,
    pub(crate) visible: bool,
}

pub(crate) fn defaults<C: LayoutColumn>(columns: &[C]) -> ColumnPreferences {
    let mut visibility: BTreeMap<_, _> = columns
        .iter()
        .map(|c| (c.key().to_owned(), !c.default_hidden()))
        .collect();
    let mut order = Vec::with_capacity(columns.len());
    if visibility.len() == columns.len() {
        for pin in [ColumnPin::Left, ColumnPin::None, ColumnPin::Right] {
            order.extend(
                columns
                    .iter()
                    .filter(|c| c.pin() == pin)
                    .map(|c| c.key().to_owned()),
            );
        }
    } else {
        // Descriptors can come from callers. As before, the first definition
        // owns the pin, even when a key occurs more than once.
        let mut pins = HashMap::with_capacity(visibility.len());
        for column in columns {
            pins.entry(column.key()).or_insert(column.pin());
            order.push(column.key().to_owned());
        }
        order.sort_by_key(|key| pins[key.as_str()].zone());
    }
    if let Some(first) = order.first()
        && !visibility.values().any(|&v| v)
    {
        let key = columns
            .iter()
            .find(|c| !c.default_hidden())
            .map_or(first.as_str(), LayoutColumn::key);
        visibility.insert(key.to_owned(), true);
    }
    ColumnPreferences {
        order,
        visibility,
        widths: BTreeMap::new(),
    }
}

pub(crate) fn arrange<'a, 'k, C: LayoutColumn>(
    columns: &'a [C],
    prefs: &ColumnPreferences,
    order: impl Iterator<Item = &'k str>,
) -> Vec<Slot<'a, C>> {
    if columns.is_empty() {
        return Vec::new();
    }
    let mut remaining = HashMap::with_capacity(columns.len());
    for column in columns {
        let key = column.key();
        // Keep the first definition's metadata and the last visibility
        // default, just like descriptor reconciliation and schema lookup.
        let visible = prefs
            .visibility
            .get(key)
            .copied()
            .unwrap_or(!column.default_hidden());
        remaining
            .entry(key)
            .and_modify(|slot: &mut Slot<'_, C>| slot.visible = visible)
            .or_insert(Slot { column, visible });
    }
    let mut result = Vec::with_capacity(remaining.len());
    // Removing consumes exactly one match, ignoring duplicates and stale keys.
    for key in order {
        if let Some(slot) = remaining.remove(key) {
            result.push(slot);
            if remaining.is_empty() {
                break;
            }
        }
    }
    if !remaining.is_empty() {
        for column in columns {
            if let Some(slot) = remaining.remove(column.key()) {
                result.push(slot);
            }
        }
    }
    drop(remaining);
    result.sort_by_key(|s| s.column.pin().zone());
    if !result.is_empty() && !result.iter().any(|s| s.visible) {
        let fallback = columns
            .iter()
            .find(|c| !c.default_hidden())
            .and_then(|c| result.iter().position(|s| s.column.key() == c.key()))
            .unwrap_or(0);
        result[fallback].visible = true;
    }
    result
}

pub(crate) fn width(prefs: &ColumnPreferences, key: &str) -> Option<f32> {
    prefs
        .widths
        .get(key)
        .copied()
        .filter(|w| w.is_finite() && *w > 0.0)
}

pub(crate) fn reconcile<'k, C: LayoutColumn>(
    columns: &[C],
    prefs: &ColumnPreferences,
    order: impl Iterator<Item = &'k str>,
) -> ColumnPreferences {
    let layout = arrange(columns, prefs, order);
    let mut next = ColumnPreferences {
        order: Vec::with_capacity(layout.len()),
        ..Default::default()
    };
    for slot in layout {
        let key = slot.column.key();
        next.order.push(key.to_owned());
        next.visibility.insert(key.to_owned(), slot.visible);
        if let Some(width) = width(prefs, key) {
            next.widths.insert(key.to_owned(), width);
        }
    }
    next
}
