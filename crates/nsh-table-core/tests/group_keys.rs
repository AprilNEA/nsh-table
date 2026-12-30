//! Group identity is independent of map capacity, hash iteration and row order.

use nsh_table_core::{GroupedSnapshot, ProcessingMode, TableSchema, TableState, evaluate};

#[test]
fn first_equivalent_key_survives_collisions_and_repeated_indices() {
    #[derive(Debug, Eq)]
    struct Key {
        team: u32,
        first_id: u32,
    }
    impl PartialEq for Key {
        fn eq(&self, other: &Self) -> bool {
            self.team == other.team
        }
    }
    impl std::hash::Hash for Key {
        fn hash<H: std::hash::Hasher>(&self, state: &mut H) {
            state.write_u8(0);
        }
    }
    let rows = [1_u32, 2, 3, 4];
    let schema = TableSchema::builder(u32::to_string).build();
    let mut snapshot = evaluate(
        &schema,
        &rows,
        &TableState::default(),
        ProcessingMode::Client,
    );
    snapshot.visible_indices = vec![3, 2, 1, 0, 3, 0, 3];
    snapshot.data_start = 20;
    snapshot.row_count = 27;
    let mut visits = Vec::new();
    let grouped = GroupedSnapshot::new(&rows, &snapshot, |&id| {
        visits.push(id);
        Key {
            team: id % 3,
            first_id: id,
        }
    })
    .unwrap();
    assert_eq!(visits, [4, 3, 2, 1, 4, 1, 4]);
    let groups = grouped.groups();
    let summary = groups.iter().map(|g| (g.key().first_id, g.count()));
    assert_eq!(summary.collect::<Vec<_>>(), [(4, 5), (3, 1), (2, 1)]);
    let positions = groups[0].rows().iter().map(|r| r.snapshot_index);
    assert_eq!(positions.collect::<Vec<_>>(), [0, 3, 4, 5, 6]);
    assert_eq!(groups[1].rows()[0].logical_position, Some(21));
    assert!(std::ptr::eq(groups[2].rows()[0].row, &rows[1]));
    assert_eq!(groups[0].fold(0, |acc, member| acc + member.row), 14);
}

#[test]
fn early_key_density_is_only_a_hint_for_later_groups() {
    let rows: Vec<_> = (0..4096usize).collect();
    let schema = TableSchema::builder(usize::to_string).build();
    let mut snapshot = evaluate(
        &schema,
        &rows,
        &TableState::default(),
        ProcessingMode::Client,
    );
    snapshot.visible_indices.reverse();
    for distinct in [63, 64, 65, 127, 128, 129, 256, rows.len()] {
        let key = |&id: &usize| (rows.len() - 1 - id) % distinct;
        let grouped = GroupedSnapshot::new(&rows, &snapshot, key).unwrap();
        assert_eq!(grouped.groups().len(), distinct);
        for (index, group) in grouped.groups().iter().enumerate() {
            assert_eq!(*group.key(), index);
            let expected = (index..rows.len()).step_by(distinct);
            assert!(group.rows().iter().map(|r| r.snapshot_index).eq(expected));
            assert!(group.rows().iter().all(|r| key(r.row) == *group.key()));
        }
    }
}
