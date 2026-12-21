//! Integration tests for domain-ID multi-row selection and Shift-range selection.

use nsh_table_core::{CheckState, RowSelectionState};

#[test]
fn shift_range_and_tri_state_preserve_off_page_ids() {
    let ids = ["h-1", "h-2", "h-3", "h-4", "h-5"];
    let mut sel = RowSelectionState::new();
    sel.toggle("h-2");
    sel.select_range(&ids, "h-4");
    assert!(sel.is_selected("h-2"));
    assert!(sel.is_selected("h-3"));
    assert!(sel.is_selected("h-4"));
    assert_eq!(sel.header_state(&ids), CheckState::Indeterminate);

    let filtered = ["h-1", "h-5"];
    sel.toggle_all_visible(&filtered);
    assert_eq!(sel.header_state(&ids), CheckState::Checked);

    sel.toggle_all_visible(&filtered);
    assert!(sel.is_selected("h-2"));
    assert!(!sel.is_selected("h-1"));
    assert!(!sel.is_selected("h-5"));
}

#[test]
fn retain_existing_prunes_deleted_ids_and_stale_anchor() {
    let mut sel = RowSelectionState::new();
    sel.toggle("h-1");
    sel.toggle("h-2");
    sel.retain_existing(&["h-1"]);
    assert_eq!(sel.len(), 1);
    assert!(sel.is_selected("h-1"));
    assert!(!sel.is_selected("h-2"));
}

#[test]
fn header_state_depends_on_visible_membership_not_total_selection_count() {
    let mut selection = RowSelectionState::new();
    assert_eq!(selection.header_state(&["a"]), CheckState::Unchecked);
    selection.set("a", true);
    assert_eq!(selection.header_state::<&str>(&[]), CheckState::Unchecked);
    assert_eq!(selection.header_state(&["b", "c"]), CheckState::Unchecked);
    assert_eq!(selection.header_state(&["a"]), CheckState::Checked);
    for ids in [["a", "b"], ["b", "a"]] {
        assert_eq!(selection.header_state(&ids), CheckState::Indeterminate);
    }
}
