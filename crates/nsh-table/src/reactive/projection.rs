//! The local data of a client page or server window, without a server offset.

use std::rc::Rc;

use nsh_core::prelude::{Memo, Prop, ReadSignal, Signal, computed};
use nsh_table_core::{
    ProcessingMode, TableQuery, TableSchema, TableSnapshot, TableState, evaluate,
};

#[derive(PartialEq)]
pub(super) enum Loaded {
    Client(TableSnapshot),
    Manual(Vec<String>),
}

impl Loaded {
    pub(super) fn bind<T: 'static>(
        schema: Rc<TableSchema<T>>,
        rows: ReadSignal<Vec<T>>,
        state: Signal<TableState>,
        query: Memo<TableQuery>,
        mode: Prop<ProcessingMode>,
    ) -> Memo<Self> {
        // A new origin or total does not change the supplied batch unless it
        // changes how much of the prefix is still inside the result set.
        let window = computed(move || match mode.get() {
            ProcessingMode::Client => None,
            ProcessingMode::Manual {
                total_rows,
                data_start,
            } => Some(rows.with(|r| r.len().min(total_rows.saturating_sub(data_start)))),
        });
        computed(move || match window.get() {
            Some(len) => rows.with(|data| {
                Self::Manual(
                    data[..len]
                        .iter()
                        .map(|row| schema.row_id_of(row))
                        .collect(),
                )
            }),
            None => {
                // Track query intent, not selection or layout. Read the original
                // state to avoid cloning filters and sort keys on a row refresh.
                query.with(|_| ());
                rows.with(|data| {
                    state.with_untracked(|s| {
                        Self::Client(evaluate(&schema, data, s, ProcessingMode::Client))
                    })
                })
            }
        })
    }

    pub(super) fn ids(&self) -> &[String] {
        match self {
            Self::Client(page) => &page.visible_ids,
            Self::Manual(ids) => ids,
        }
    }

    // Call only with a loaded slot, after resolving its ID.
    pub(super) fn source_index(&self, slot: usize) -> usize {
        match self {
            Self::Client(page) => page.visible_indices[slot],
            Self::Manual(_) => slot,
        }
    }

    pub(super) fn positions(&self) -> Positions {
        let indices = match self {
            Self::Manual(ids) => return Positions::Window(0..ids.len()),
            Self::Client(page) => &page.visible_indices,
        };
        let start = indices.first().copied().unwrap_or(0);
        if let Some(end) = start.checked_add(indices.len())
            && indices.iter().copied().eq(start..end)
        {
            Positions::Window(start..end)
        } else {
            Positions::Gather(indices.as_slice().into())
        }
    }
}

// Keep the exact projection order. Equal endpoints alone are not enough.
#[derive(PartialEq)]
pub(super) enum Positions {
    Window(std::ops::Range<usize>),
    Gather(Box<[usize]>),
}
