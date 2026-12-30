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

#[test]
fn empty_selection_without_an_anchor_does_not_read_the_dataset() {
    struct Unread;
    impl AsRef<str> for Unread {
        fn as_ref(&self) -> &str {
            panic!("there is no membership or anchor to reconcile")
        }
    }
    let mut selection = RowSelectionState::new();
    selection.retain_existing(&[Unread]);
    assert_eq!(selection, RowSelectionState::new());
    selection.select_range(&[Unread], "target");
    assert!(selection.is_selected("target"));
}

#[test]
fn an_unchecked_anchor_survives_only_while_its_id_exists() {
    let mut selection = RowSelectionState::new();
    selection.set("b", false);
    assert!(selection.is_empty());
    let mut removed = selection.clone();
    selection.retain_existing(&["d", "b", "b"]);
    removed.retain_existing(&["a", "c", "d"]);
    let page = ["a", "b", "c", "d"];
    selection.select_range(&page, "d");
    removed.select_range(&page, "d");
    assert!(selection.ids().eq(["b", "c", "d"]));
    assert!(removed.ids().eq(["d"]));
    selection.retain_existing::<&str>(&[]);
    assert_eq!(selection, RowSelectionState::new());
}

#[test]
fn bulk_toggle_preserves_the_anchor_and_handles_repeated_visible_ids() {
    let mut selection = RowSelectionState::new();
    selection.set("offline", true);
    selection.set("b", true);
    let page = ["b", "b", "d", "c", "d"];
    selection.toggle_all_visible(&page);
    assert!(selection.ids().eq(["b", "c", "d", "offline"]));
    assert_eq!(selection.header_state(&page), CheckState::Checked);
    selection.toggle_all_visible(&page);
    assert!(selection.ids().eq(["offline"]));
    selection.toggle_all_visible::<&str>(&[]);
    selection.select_range(&["a", "b", "c", "d"], "d");
    assert!(selection.ids().eq(["b", "c", "d", "offline"]));
}

#[test]
fn reversed_ranges_use_the_first_occurrence_and_toggle_missing_targets() {
    let mut selection = RowSelectionState::new();
    let page = ["d", "a", "b", "a", "c", "e"];
    selection.set("b", true);
    selection.set("c", true);
    selection.select_range(&page, "a");
    assert!(selection.ids().eq(["a", "b", "c"]));
    selection.select_range(&page, "b");
    assert!(selection.ids().eq(["c"]));
    selection.select_range(&page, "outside");
    selection.select_range(&page, "e");
    assert!(selection.ids().eq(["c", "e", "outside"]));
}

#[test]
fn reconciliation_is_independent_of_input_order_density_and_duplicates() {
    let ids: Vec<_> = (0..192).map(|i| format!("r{i:03}")).collect();
    for stride in [1, 3, 19, 192] {
        for anchor in ["r000", "r003", "r191", "gone"] {
            let mut initial = RowSelectionState::new();
            let mut expected = RowSelectionState::new();
            let mut existing = vec![];
            for (i, id) in ids.iter().enumerate() {
                if i % stride == 0 {
                    initial.set(id, true);
                    if i % 3 != 0 {
                        expected.set(id, true);
                    }
                }
                if i % 3 != 0 {
                    existing.extend([id, id]);
                }
            }
            initial.set(anchor, false);
            expected.set(anchor, false);
            if !existing.iter().any(|id| id.as_str() == anchor) {
                // Build an expected selection with no anchor via bulk selection.
                let keep: Vec<_> = expected.ids().map(str::to_owned).collect();
                expected.clear();
                expected.toggle_all_visible(&keep);
            }
            for _ in 0..3 {
                let mut selection = initial.clone();
                selection.retain_existing(&existing);
                assert_eq!(selection, expected, "stride={stride} anchor={anchor}");
                existing.reverse();
                existing.rotate_left(17);
            }
        }
    }
}

#[test]
fn selecting_a_nearly_complete_page_does_not_lose_hidden_members() {
    let page: Vec<_> = (0..128).map(|i| format!("row-{i}")).collect();
    for gap in [0, 1, 63, 127] {
        let mut selection = RowSelectionState::new();
        selection.set("hidden", true);
        for (i, id) in page.iter().enumerate() {
            if i != gap {
                selection.set(id, true);
            }
        }
        selection.toggle_all_visible(&page);
        assert_eq!(selection.header_state(&page), CheckState::Checked);
        assert_eq!(selection.len(), page.len() + 1);
        assert!(selection.is_selected("hidden"));
    }
}

#[test]
fn repeated_ids_across_large_batches_are_listed_once_in_sorted_order() {
    let prefix = "北".repeat(128);
    let keys: Vec<_> = (0..513).map(|i| format!("{prefix}-{i:03}")).collect();
    let mut page: Vec<_> = (0..4_096).map(|i| &keys[i * 17 % keys.len()]).collect();
    page.push(&keys[512]);
    let mut selection = RowSelectionState::new();
    selection.toggle_all_visible(&page);
    assert!(selection.ids().eq(keys.iter().map(String::as_str)));
    selection.toggle_all_visible(&page);
    assert_eq!(selection, RowSelectionState::new());

    selection.set(&keys[0], false);
    selection.select_range(&page, &keys[512]);
    let end = page.iter().position(|&id| id == &keys[512]).unwrap();
    let mut expected = page[..=end].to_vec();
    expected.sort_unstable();
    expected.dedup();
    assert!(selection.ids().eq(expected.into_iter().map(String::as_str)));
}

#[cfg(feature = "serde")]
#[test]
fn saved_selection_keeps_sorted_members_and_an_unchecked_anchor() {
    let mut selection = RowSelectionState::new();
    selection.set("b", false);
    selection.toggle_all_visible(&["z", "a", "z"]);
    selection.retain_existing(&["z", "c", "b", "a"]);
    let saved = serde_json::to_value(&selection).unwrap();
    assert_eq!(
        saved,
        serde_json::json!({"selected": ["a", "z"], "anchor": "b"})
    );
    let mut restored: RowSelectionState = serde_json::from_value(saved).unwrap();
    restored.select_range(&["a", "b", "c", "d"], "d");
    assert!(restored.ids().eq(["a", "b", "c", "d", "z"]));
}

#[test]
fn unchecking_a_whole_ordered_set_keeps_the_shift_anchor() {
    let mut page: Vec<_> = (0..256).map(|i| format!("row-{i:03}")).collect();
    for _ in 0..2 {
        let mut selection = RowSelectionState::new();
        selection.toggle_all_visible(&page);
        selection.set(&page[93], true);
        assert_eq!(selection.header_state(&page), CheckState::Checked);
        selection.toggle_all_visible(&page);
        assert!(selection.is_empty());
        assert_eq!(selection.header_state(&page), CheckState::Unchecked);
        selection.select_range(&page, &page[96]);
        assert_eq!(selection.len(), 4);
        assert!(page[93..=96].iter().all(|key| selection.is_selected(key)));
        page.reverse();
    }
}

#[test]
fn equal_counts_do_not_prove_an_ordered_page_is_the_selection() {
    let all: Vec<_> = (0..128).map(|i| format!("東京-{i:03}")).collect();
    let mut initial = RowSelectionState::new();
    initial.toggle_all_visible(&all);
    for gap in [0, 1, 31, 32, 64, 126, 127] {
        let mut page: Vec<_> = all.iter().map(String::as_str).collect();
        page[gap] = page[(gap + 1) % page.len()];
        for _ in 0..2 {
            let mut selection = initial.clone();
            assert_eq!(selection.header_state(&page), CheckState::Checked);
            selection.toggle_all_visible(&page);
            assert!(selection.ids().eq([all[gap].as_str()]));
            page.reverse();
        }
        page[gap] = "new";
        let mut selection = initial.clone();
        assert_eq!(selection.header_state(&page), CheckState::Indeterminate);
        selection.toggle_all_visible(&page);
        assert!(selection.is_selected("new"));
        assert_eq!(selection.len(), all.len() + 1);
        assert_eq!(selection.header_state(&page), CheckState::Checked);
        selection.toggle_all_visible(&page);
        assert!(selection.ids().eq([all[gap].as_str()]));
    }
}
