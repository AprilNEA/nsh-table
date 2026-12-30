//! Header status and page selection on precomputed domain IDs.

use nsh_table_core::{CheckState, RowSelectionState};

use super::measure;

pub(super) fn run(ids: &[String]) {
    let select = || {
        let mut selection = RowSelectionState::new();
        selection.toggle_all_visible(ids);
        selection
    };
    let mut full = select();
    assert_eq!(full.len(), ids.len());
    measure("selection: select all from empty", select);

    let last = ids.last().unwrap();
    measure("selection: uncheck last + fill", || {
        full.set(last, false);
        full.toggle_all_visible(ids);
        full.len()
    });
    assert_eq!(full.len(), ids.len());

    let mut sparse = RowSelectionState::new();
    sparse.toggle_all_visible(&ids[ids.len() - 64..]);
    let before = sparse.clone();
    measure("selection: retain 64 IDs", || {
        sparse.retain_existing(ids);
        sparse.len()
    });
    assert_eq!(sparse, before);

    // Numeric row order need not be byte order ("10" sorts before "2").
    let mut ordered: Vec<_> = ids.iter().map(String::as_str).collect();
    ordered.sort_unstable();
    assert_eq!(full.header_state(&ordered), CheckState::Checked);
    measure("selection: header by ID", || full.header_state(&ordered));
    ordered.reverse();
    assert_eq!(full.header_state(&ordered), CheckState::Checked);
    measure("selection: header by ID, reversed", || {
        full.header_state(&ordered)
    });
}
