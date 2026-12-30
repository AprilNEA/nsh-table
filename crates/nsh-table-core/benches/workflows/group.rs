use super::{Row, measure};
use nsh_table_core::{GroupedSnapshot, TableSnapshot};

pub(super) fn run(rows: &[Row], snapshot: &TableSnapshot) {
    let totals = || {
        let groups = GroupedSnapshot::new(rows, snapshot, |r| r.load % 16).unwrap();
        groups
            .groups()
            .iter()
            .map(|g| g.fold(0_u64, |n, row| n + u64::from(row.row.load)))
            .collect::<Vec<_>>()
    };
    let expected: u64 = snapshot
        .visible_indices
        .iter()
        .map(|&i| u64::from(rows[i].load))
        .sum();
    assert_eq!(totals().iter().sum::<u64>(), expected);
    measure("groups: 16 keys + totals", totals);

    let unique = || GroupedSnapshot::new(rows, snapshot, |r| r.id.as_str()).unwrap();
    let groups = unique();
    assert_eq!(groups.groups().len(), snapshot.visible_indices.len());
    for (group, &index) in groups.groups().iter().zip(&snapshot.visible_indices) {
        assert_eq!(group.count(), 1);
        assert_eq!(*group.key(), rows[index].id.as_str());
        assert_eq!(group.rows()[0].source_index, index);
    }
    drop(groups);
    measure("groups: unique borrowed IDs", unique);
}
