//! Separate tree construction from display of a small expanded prefix.

use nsh_table_core::{Expansion, TableSnapshot, TreeSnapshot};

use super::{Row, measure};

pub(super) fn run(rows: &[Row], snapshot: &TableSnapshot) {
    let expansion = Expansion::default();
    measure("tree: build + traverse", || {
        TreeSnapshot::new(rows, snapshot, |r| r.parent.as_deref())
            .unwrap()
            .items(&expansion)
            .map(|row| row.depth)
            .sum::<usize>()
    });
    let roots = TreeSnapshot::new(rows, snapshot, |_| None::<&str>).unwrap();
    measure("tree: first 25 roots", || {
        roots
            .items(&expansion)
            .take(25)
            .map(|r| r.source_index)
            .sum::<usize>()
    });
    if let Some(first) = snapshot.visible_ids.first() {
        let star = TreeSnapshot::new(rows, snapshot, |row| {
            (row.id != *first).then_some(first.as_str())
        })
        .unwrap();
        measure("tree: first 25 in wide branch", || {
            star.items(&expansion)
                .take(25)
                .map(|r| r.source_index)
                .sum::<usize>()
        });
    }
}
