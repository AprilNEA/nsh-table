//! Compare borrowed layout fields before copying them into a reactive memo.

use std::{cell::RefCell, rc::Rc};

use nsh_core::prelude::{Memo, Signal, computed};
use nsh_table_core::{ColumnPreferences, TableState};

// NSH reruns the projection on every state write, even for selection and
// width changes. Share the value with the memo until this exact field changes.
pub(super) fn layout_field<T: Clone + Default + Eq + 'static>(
    state: Signal<TableState>,
    field: fn(&ColumnPreferences) -> &T,
) -> Memo<Rc<T>> {
    let previous = RefCell::new(Rc::new(T::default()));
    computed(move || {
        state.with(|s| {
            let current = field(&s.columns);
            let mut last = previous.borrow_mut();
            if last.as_ref() != current {
                *last = Rc::new(current.clone());
            }
            Rc::clone(&last)
        })
    })
}
