//! Grouping reuses the current snapshot without querying or cloning business rows.

use nsh_table_core::{
    PaginationState, ProcessingMode, SortEntry, SortingState, TableSchema, TableState, col,
    evaluate,
    group::{Expansion, GroupError, GroupItem, GroupedSnapshot},
};

#[derive(Debug)]
struct Record {
    id: u32,
    team: String,
    amount: u32,
}

fn rows() -> Vec<Record> {
    [
        (1, "west", 9),
        (2, "east", 8),
        (3, "west", 2),
        (4, "east", 1),
    ]
    .into_iter()
    .map(|(id, team, amount)| Record {
        id,
        team: team.to_owned(),
        amount,
    })
    .collect()
}

fn schema() -> TableSchema<Record> {
    TableSchema::builder(|row: &Record| row.id.to_string())
        .column(col::text("team", "Team", |row: &Record| row.team.clone()))
        .column(col::number(
            "amount",
            "Amount",
            |row: &Record| Some(f64::from(row.amount)),
            |value| value.to_string(),
        ))
        .build()
}

fn sorted_state() -> TableState {
    TableState {
        sorting: SortingState {
            entries: vec![SortEntry::asc("amount")],
        },
        ..TableState::default()
    }
}

#[test]
fn sorted_members_keep_snapshot_order_and_groups_follow_first_appearance() {
    let rows = rows();
    let snapshot = evaluate(&schema(), &rows, &sorted_state(), ProcessingMode::Client);
    assert_eq!(snapshot.visible_indices, [3, 2, 1, 0]);
    let grouped = GroupedSnapshot::new(&rows, &snapshot, |row| row.team.as_str()).unwrap();
    assert_eq!(grouped.groups().len(), 2);
    assert_eq!(*grouped.groups()[0].key(), "east");
    assert_eq!(*grouped.groups()[1].key(), "west");
    let east = &grouped.groups()[0];
    assert_eq!(east.count(), 2);
    assert_eq!(
        east.rows()
            .iter()
            .map(|member| member.source_index)
            .collect::<Vec<_>>(),
        [3, 1]
    );
    assert_eq!(
        east.rows()
            .iter()
            .map(|member| member.snapshot_index)
            .collect::<Vec<_>>(),
        [0, 2]
    );
    assert_eq!(
        east.rows()
            .iter()
            .map(|member| member.logical_position)
            .collect::<Vec<_>>(),
        [Some(0), Some(2)]
    );
    assert!(std::ptr::eq(east.rows()[0].row, &rows[3]));
    assert_eq!(east.fold(0_u32, |sum, member| sum + member.row.amount), 9);
    assert_eq!(
        east.fold(Vec::new(), |mut ids, member| {
            ids.push(member.row.id);
            ids
        }),
        [4, 2]
    );
}

#[test]
fn filtering_and_local_pagination_are_not_reapplied_or_aggregated_globally() {
    let rows = rows();
    let mut state = sorted_state();
    state.filters.search = "west".to_owned();
    state.pagination = Some(PaginationState {
        page_index: 1,
        page_size: 1,
    });
    let snapshot = evaluate(&schema(), &rows, &state, ProcessingMode::Client);
    assert_eq!(snapshot.filtered_rows, 2);
    assert_eq!(snapshot.visible_indices, [0]);
    let grouped = GroupedSnapshot::new(&rows, &snapshot, |row| row.team.as_str()).unwrap();
    let west = &grouped.groups()[0];
    assert_eq!(west.count(), 1);
    assert_eq!(west.fold(0_u32, |sum, member| sum + member.row.amount), 9);
    assert_eq!(west.rows()[0].source_index, 0);
    assert_eq!(west.rows()[0].snapshot_index, 0);
    assert_eq!(west.rows()[0].logical_position, Some(0));
}

#[test]
fn local_page_after_sorting_keeps_only_the_current_page() {
    let rows = rows();
    let mut state = sorted_state();
    state.pagination = Some(PaginationState {
        page_index: 1,
        page_size: 2,
    });
    let snapshot = evaluate(&schema(), &rows, &state, ProcessingMode::Client);
    assert_eq!(snapshot.visible_indices, [1, 0]);
    let grouped = GroupedSnapshot::new(&rows, &snapshot, |row| row.team.as_str()).unwrap();
    assert_eq!(
        grouped
            .groups()
            .iter()
            .map(|group| group.count())
            .sum::<usize>(),
        2
    );
    assert_eq!(grouped.groups()[0].rows()[0].source_index, 1);
    assert_eq!(grouped.groups()[0].rows()[0].logical_position, Some(0));
    assert_eq!(grouped.groups()[1].rows()[0].logical_position, Some(1));
}

#[test]
fn server_window_preserves_loaded_order_and_original_absolute_positions() {
    let rows = rows();
    let mut state = sorted_state();
    state.filters.search = "does not match".to_owned();
    state.pagination = Some(PaginationState::new(1));
    let snapshot = evaluate(
        &schema(),
        &rows,
        &state,
        ProcessingMode::Manual {
            total_rows: 104,
            data_start: 100,
        },
    );
    let grouped = GroupedSnapshot::new(&rows, &snapshot, |row| row.team.as_str()).unwrap();
    let west = &grouped.groups()[0];
    assert_eq!(*west.key(), "west");
    assert_eq!(west.count(), 2);
    assert_eq!(west.rows()[0].source_index, 0);
    assert_eq!(west.rows()[0].logical_position, Some(100));
    assert_eq!(west.rows()[1].source_index, 2);
    assert_eq!(west.rows()[1].logical_position, Some(102));
    assert_eq!(west.fold(0_u32, |sum, member| sum + member.row.amount), 11);
    assert_eq!(grouped.items(&Expansion::default()).count(), 6);
    assert_eq!(snapshot.row_count, 104);
}

#[test]
fn collapse_emits_headers_and_keeps_aggregates_and_key_state_across_snapshots() {
    let rows = rows();
    let snapshot = evaluate(
        &schema(),
        &rows,
        &TableState::default(),
        ProcessingMode::Client,
    );
    let grouped = GroupedSnapshot::new(&rows, &snapshot, |row| row.team.clone()).unwrap();
    let mut expansion = Expansion::default();
    assert!(expansion.is_expanded("unknown"));
    expansion.set_expanded("west".to_owned(), false);
    assert!(!expansion.is_expanded("west"));
    let items = grouped.items(&expansion).collect::<Vec<_>>();
    assert_eq!(items.len(), 4);
    assert!(
        matches!(&items[0], GroupItem::Header { key, count: 2, expanded: false } if key.as_str() == "west")
    );
    assert!(
        matches!(&items[1], GroupItem::Header { key, count: 2, expanded: true } if key.as_str() == "east")
    );
    assert!(
        matches!(&items[2], GroupItem::Row { row, source_index: 1, snapshot_index: 1, logical_position: Some(1), .. } if row.id == 2)
    );
    assert_eq!(
        grouped.groups()[0].fold(0_u32, |sum, member| sum + member.row.amount),
        11
    );

    let sorted = evaluate(&schema(), &rows, &sorted_state(), ProcessingMode::Client);
    let regrouped = GroupedSnapshot::new(&rows, &sorted, |row| row.team.clone()).unwrap();
    assert_eq!(regrouped.items(&expansion).count(), 4);
    assert!(expansion.toggle("west".to_owned()));
    assert_eq!(regrouped.items(&expansion).count(), 6);
    assert!(!expansion.toggle("east".to_owned()));
    expansion.set_expanded("west".to_owned(), false);
    assert_eq!(regrouped.items(&expansion).count(), 2);
    expansion.clear();
    assert_eq!(regrouped.items(&expansion).count(), 6);
}

#[test]
fn empty_and_filtered_empty_snapshots_have_no_groups_or_accessor_calls() {
    let schema = schema();
    let rows = rows();
    let mut filtered = TableState::default();
    filtered.filters.search = "missing".to_owned();
    let snapshots = [
        evaluate(&schema, &[], &TableState::default(), ProcessingMode::Client),
        evaluate(&schema, &rows, &filtered, ProcessingMode::Client),
        evaluate(
            &schema,
            &[],
            &TableState::default(),
            ProcessingMode::Manual {
                total_rows: 100,
                data_start: 50,
            },
        ),
    ];
    for snapshot in snapshots {
        let grouped = GroupedSnapshot::new(&rows, &snapshot, |_: &Record| -> () {
            panic!("an empty view must not invoke the key accessor")
        })
        .unwrap();
        assert!(grouped.groups().is_empty());
        assert_eq!(grouped.items(&Expansion::default()).count(), 0);
    }
}

#[test]
fn mismatched_row_slice_returns_error_before_any_business_accessor_runs() {
    let rows = rows();
    let snapshot = evaluate(
        &schema(),
        &rows,
        &TableState::default(),
        ProcessingMode::Client,
    );
    let mut calls = 0;
    let error = GroupedSnapshot::new(&rows[..1], &snapshot, |_| {
        calls += 1;
    })
    .unwrap_err();
    assert_eq!(calls, 0);
    assert_eq!(
        error,
        GroupError {
            snapshot_index: 1,
            source_index: 1,
            rows_len: 1
        }
    );
    assert_eq!(
        error.to_string(),
        "snapshot entry 1 refers to source index 1 outside 1 rows"
    );
}

#[test]
fn non_clone_rows_and_keys_are_supported_and_accessor_runs_once_per_member() {
    #[derive(Debug, PartialEq, Eq, Hash)]
    struct Key(u32);
    let rows = rows();
    let snapshot = evaluate(
        &schema(),
        &rows,
        &TableState::default(),
        ProcessingMode::Client,
    );
    let mut calls = 0;
    let grouped = GroupedSnapshot::new(&rows, &snapshot, |row| {
        calls += 1;
        Key(row.amount % 2)
    })
    .unwrap();
    assert_eq!(calls, 4);
    assert_eq!(grouped.groups()[0].key(), &Key(1));
    assert_eq!(grouped.groups()[0].count(), 2);
    let mut expansion = Expansion::default();
    expansion.set_expanded(Key(1), false);
    assert_eq!(grouped.items(&expansion).count(), 4);
}

#[test]
fn malformed_logical_extent_and_offset_overflow_do_not_panic() {
    let rows = rows();
    let mut snapshot = evaluate(
        &schema(),
        &rows,
        &TableState::default(),
        ProcessingMode::Client,
    );
    snapshot.data_start = usize::MAX;
    snapshot.row_count = usize::MAX;
    let grouped = GroupedSnapshot::new(&rows, &snapshot, |_| ()).unwrap();
    assert!(
        grouped.groups()[0]
            .rows()
            .iter()
            .all(|row| row.logical_position.is_none())
    );
    assert_eq!(grouped.groups()[0].count(), 4);
}

#[test]
fn duplicate_indices_are_preserved_and_visible_ids_are_not_used_as_a_second_registry() {
    let rows = rows();
    let mut snapshot = evaluate(
        &schema(),
        &rows,
        &TableState::default(),
        ProcessingMode::Client,
    );
    snapshot.visible_indices = vec![2, 0, 2];
    snapshot.visible_ids.clear();
    let grouped = GroupedSnapshot::new(&rows, &snapshot, |_| ()).unwrap();
    assert_eq!(
        grouped.groups()[0]
            .rows()
            .iter()
            .map(|row| row.source_index)
            .collect::<Vec<_>>(),
        [2, 0, 2]
    );
    assert_eq!(
        grouped.groups()[0].fold(0_u32, |sum, row| sum + row.row.amount),
        13
    );
}
